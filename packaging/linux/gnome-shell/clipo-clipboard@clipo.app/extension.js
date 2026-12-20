import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const SOCKET_NAME = 'clipo-gnome-clipboard-v1.sock';
const APP_ID = 'app.clipo';
const CHUNK = 64 * 1024;
const MAX_IMAGE = 64 * 1024 * 1024;
const MAX_HEADER = 8192;
const MAX_CONNECTIONS = 4;
const TIMEOUT_MS = 1800;
const PRIORITY = GLib.PRIORITY_DEFAULT;
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const formatsAllowed = new Set([
    'text/plain;charset=utf-8', 'UTF8_STRING', 'text/plain', 'STRING',
    'text/uri-list', 'x-special/gnome-copied-files',
    'image/png', 'image/tiff', 'image/jpeg',
]);
const privateFormats = new Set([
    'x-kde-passwordManagerHint',
    'application/x-nspasteboard-concealed-type',
    'application/x-keepassxc-secret',
]);

Gio._promisify(Gio.InputStream.prototype, 'read_bytes_async');
Gio._promisify(Gio.OutputStream.prototype, 'write_all_async');
Gio._promisify(Gio.InputStream.prototype, 'close_async');
Gio._promisify(Gio.IOStream.prototype, 'close_async');
Gio._promisify(Meta.SelectionSource.prototype, 'read_async');

class RequestError extends Error {
    constructor(code) {
        super(code);
        this.code = code;
    }
}

async function readExact(stream, size, cancel) {
    const data = new Uint8Array(size);
    let offset = 0;
    while (offset < size) {
        const bytes = await stream.read_bytes_async(size - offset, PRIORITY, cancel);
        const chunk = bytes.get_data();
        if (chunk.length === 0)
            throw new RequestError('incomplete');
        data.set(chunk, offset);
        offset += chunk.length;
    }
    return data;
}

async function readHeader(stream, cancel) {
    const size = new DataView((await readExact(stream, 4, cancel)).buffer).getUint32(0);
    if (size === 0 || size > MAX_HEADER)
        throw new RequestError('invalid');
    return JSON.parse(decoder.decode(await readExact(stream, size, cancel)));
}

async function writeFrame(output, bytes, cancel) {
    const header = new Uint8Array(4);
    new DataView(header.buffer).setUint32(0, bytes.length);
    await output.write_all_async(header, PRIORITY, cancel);
    if (bytes.length > 0)
        await output.write_all_async(bytes, PRIORITY, cancel);
}

async function reply(output, value, cancel) {
    await writeFrame(output, encoder.encode(JSON.stringify(value)), cancel);
}

async function readUpload(input, {mime, size}, cancel) {
    if (!formatsAllowed.has(mime) || !Number.isSafeInteger(size) ||
        size <= 0 || size > MAX_IMAGE)
        throw new RequestError('invalid');

    const bytes = new Uint8Array(size);
    let offset = 0;
    while (offset < size) {
        const segment = await input.read_bytes_async(Math.min(CHUNK, size - offset), PRIORITY, cancel);
        const data = segment.get_data();
        if (data.length === 0)
            throw new RequestError('incomplete');
        bytes.set(data, offset);
        offset += data.length;
    }
    return Meta.SelectionSourceMemory.new(mime, new GLib.Bytes(bytes));
}

export default class ClipoClipboardBridge extends Extension {
    enable() {
        this._selection = global.display.get_selection();
        this._source = null;
        this._replay = null;
        this._version = GLib.get_monotonic_time();
        this._connections = new Set();
        this._hiddenPids = new Set();
        this._hiddenWindows = new WeakSet();
        this._uid = new Gio.Credentials().get_unix_user();
        this._socket = Gio.File.new_for_path(GLib.build_filenamev([
            GLib.get_user_runtime_dir(), SOCKET_NAME,
        ]));

        try {
            let old;
            try {
                old = this._socket.query_info('unix::mode,unix::uid',
                    Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
            } catch (error) {
                if (!error.matches(Gio.IOErrorEnum, Gio.IOErrorEnum.NOT_FOUND))
                    throw error;
            }
            if (old) {
                const mode = old.get_attribute_uint32('unix::mode');
                if ((mode & 0o170000) !== 0o140000 ||
                    old.get_attribute_uint32('unix::uid') !== this._uid)
                    throw new Error('Clipo clipboard socket path is already in use');
                this._socket.delete(null);
            }

            this._service = new Gio.SocketService();
            const address = Gio.UnixSocketAddress.new(this._socket.get_path());
            this._service.add_address(address, Gio.SocketType.STREAM,
                Gio.SocketProtocol.DEFAULT, null);
            this._bound = true;
            this._socket.set_attribute_uint32('unix::mode', 0o600, Gio.FileQueryInfoFlags.NONE, null);
            this._service.connect('incoming', (_service, connection) => {
                this._handle(connection).catch(error => logError(error, 'Clipo clipboard bridge'));
                return true;
            });
            this._changed = this._selection.connect('owner-changed', (_selection, type, source) => {
                if (type !== CLIPBOARD)
                    return;
                this._source = source;
                if (source !== this._replay)
                    this._replay = null;
                this._version = Math.max(this._version + 1, GLib.get_monotonic_time());
            });
            this._service.start();
            this._windowMapped = global.window_manager.connect('map', (_manager, actor) => {
                const window = actor.meta_window;
                if (this._hiddenPids.has(window.get_pid()))
                    this._updateDockVisibility(window, true);
            });
        } catch (error) {
            this.disable();
            throw error;
        }
    }

    disable() {
        if (this._windowMapped)
            global.window_manager.disconnect(this._windowMapped);
        this._windowMapped = 0;
        for (const actor of global.get_window_actors())
            this._updateDockVisibility(actor.meta_window, false);
        this._hiddenPids?.clear();
        if (this._changed)
            this._selection.disconnect(this._changed);
        this._changed = 0;
        this._service?.stop();
        this._service?.close();
        this._service = null;
        for (const cancel of this._connections ?? [])
            cancel.cancel();
        if (this._bound) {
            this._bound = false;
            this._socket.delete(null);
        }
        this._selection = null;
        this._source = null;
        this._replay = null;
    }

    async _handle(connection) {
        const connections = this._connections;
        let cancel;
        let timeout = 0;
        try {
            const peer = connection.get_socket().get_credentials();
            if (!this._service || connections.size >= MAX_CONNECTIONS ||
                peer.get_unix_user() !== this._uid)
                return;

            cancel = new Gio.Cancellable();
            connections.add(cancel);
            timeout = GLib.timeout_add(PRIORITY, TIMEOUT_MS, () => {
                timeout = 0;
                cancel.cancel();
                return GLib.SOURCE_REMOVE;
            });
            const input = connection.get_input_stream();
            const output = connection.get_output_stream();
            const request = await readHeader(input, cancel);
            try {
                switch (request.method) {
                case 'status':
                    // Let Mutter handle any already-queued Wayland input
                    // before reporting the selection to a newly opened popup.
                    await new Promise(resolve => {
                        GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                            resolve();
                            return GLib.SOURCE_REMOVE;
                        });
                    });
                    await reply(output, this._status(), cancel);
                    break;
                case 'read':
                    await this._read(request, output, cancel);
                    break;
                case 'write': {
                    const source = await readUpload(input, request, cancel);
                    if (cancel.is_cancelled())
                        return;
                    this._replay = source;
                    this._selection.set_owner(CLIPBOARD, source);
                    await reply(output, this._status(), cancel);
                    break;
                }
                case 'dock-visibility': {
                    if (typeof request.hidden !== 'boolean' ||
                        typeof Meta.Window.prototype.hide_from_window_list !== 'function' ||
                        typeof Meta.Window.prototype.show_in_window_list !== 'function')
                        throw new RequestError('unavailable');

                    const pid = peer.get_unix_pid();
                    for (const hiddenPid of this._hiddenPids) {
                        if (!GLib.file_test(`/proc/${hiddenPid}`, GLib.FileTest.IS_DIR))
                            this._hiddenPids.delete(hiddenPid);
                    }
                    if (request.hidden)
                        this._hiddenPids.add(pid);
                    else
                        this._hiddenPids.delete(pid);
                    for (const actor of global.get_window_actors()) {
                        if (actor.meta_window.get_pid() === pid)
                            this._updateDockVisibility(actor.meta_window, request.hidden);
                    }
                    await reply(output, {done: true}, cancel);
                    break;
                }
                default:
                    throw new RequestError('invalid');
                }
            } catch (error) {
                if (!cancel.is_cancelled())
                    await reply(output, {error: error instanceof RequestError ? error.code : 'unavailable'}, cancel);
            }
        } catch (error) {
            if (!cancel?.is_cancelled() && !error.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.BROKEN_PIPE))
                logError(error, 'Clipo clipboard connection');
        } finally {
            if (timeout)
                GLib.Source.remove(timeout);
            if (cancel)
                connections.delete(cancel);
            await connection.close_async(PRIORITY, null).catch(() => {});
        }
    }

    _updateDockVisibility(window, hidden) {
        if (window.get_client_type() !== Meta.WindowClientType.WAYLAND ||
            window.get_wm_class() !== APP_ID)
            return;

        if (hidden && !window.is_skip_taskbar()) {
            window.hide_from_window_list();
            this._hiddenWindows.add(window);
        } else if (!hidden && this._hiddenWindows.delete(window)) {
            window.show_in_window_list();
        }
    }

    _status() {
        const formats = this._source && this._source !== this._replay ?
            this._source.get_mimetypes() : [];
        const available = formats.some(mime => privateFormats.has(mime)) ? [] :
            formats.filter(mime => formatsAllowed.has(mime));
        return {version: this._version, formats: available};
    }

    async _read({version, mime, limit}, output, cancel) {
        if (version !== this._version)
            throw new RequestError('changed');
        if (!Number.isSafeInteger(limit) || limit < 0 || limit > MAX_IMAGE ||
            !this._status().formats.includes(mime))
            throw new RequestError('invalid');

        const stream = await this._source.read_async(mime, cancel);
        let remaining = limit;
        await reply(output, {stream: true}, cancel);
        try {
            while (true) {
                const bytes = await stream.read_bytes_async(Math.min(CHUNK, remaining + 1), PRIORITY, cancel);
                const size = bytes.get_size();
                if (size > remaining) {
                    await reply(output, {error: 'too-large'}, cancel);
                    return;
                }
                if (size === 0) {
                    await reply(output, version === this._version ? {done: true} : {error: 'changed'}, cancel);
                    return;
                }
                await reply(output, {bytes: size}, cancel);
                await output.write_all_async(bytes.get_data(), PRIORITY, cancel);
                remaining -= size;
            }
        } finally {
            await stream.close_async(PRIORITY, null).catch(() => {});
        }
    }
}
