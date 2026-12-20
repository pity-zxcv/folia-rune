// node_shims.js — the web/Node surface a Folium main entry meets inside QuickJS. Evaluated before
// main_bootstrap.js in the main-entry context. Everything here is backed either by pure JS or by the
// synchronous host bridge `__modhost(service, action, json)`. Only what canonical sources use is
// implemented; each shim names the Node semantics it follows.
//
// Divergence record (upstream: electron/modSystem): upstream mains run in Node with real async io. Here
// the transport is a synchronous host call, so concurrency inside one mod serializes; sequential logic
// (login then request) is unaffected. `api.net.fetch` bodies are lazy pull-driven streams backed by
// host-side incremental transport reads; compatibility fallback transports may still answer one
// in-memory buffer, which the Response wrapper exposes as a stream.
'use strict';
(function () {
    const host = (service, action, payload) => {
        const text = __modhostInvoke(service, action, JSON.stringify(payload === undefined ? null : payload));
        const envelope = JSON.parse(text);
        if (envelope && envelope.ok === false) {
            const error = new Error(envelope.error && envelope.error.message ? envelope.error.message : String(envelope.error));
            if (envelope.error && envelope.error.code) error.code = envelope.error.code;
            if (envelope.error && envelope.error.errno) error.errno = envelope.error.errno;
            throw error;
        }
        return envelope ? envelope.result : undefined;
    };

    /* --- base64/hex/utf8 primitives (Buffer's encodings) --- */
    const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const b64encode = (bytes) => {
        let out = '';
        for (let index = 0; index < bytes.length; index += 3) {
            const a = bytes[index], b = bytes[index + 1], c = bytes[index + 2];
            out += B64[a >> 2];
            out += B64[((a & 3) << 4) | (b === undefined ? 0 : b >> 4)];
            out += b === undefined ? '=' : B64[((b & 15) << 2) | (c === undefined ? 0 : c >> 6)];
            out += c === undefined ? '=' : B64[c & 63];
        }
        return out;
    };
    const b64decode = (text) => {
        const clean = String(text).replace(/=+$/, '').replace(/[^A-Za-z0-9+/]/g, '');
        // Large media pieces cross this boundary as base64. Building them as a JS array first
        // costs many bytes per input byte in QuickJS and previously exhausted the runtime limit;
        // allocate the exact byte length once instead.
        const bytes = new Uint8Array(Math.floor(clean.length * 6 / 8));
        let length = 0;
        let buffer = 0, bits = 0;
        for (const ch of clean) {
            buffer = (buffer << 6) | B64.indexOf(ch);
            bits += 6;
            if (bits >= 8) {
                bits -= 8;
                bytes[length++] = (buffer >> bits) & 0xff;
            }
        }
        return bytes.length === length ? bytes : bytes.slice(0, length);
    };
    const hexEncode = (bytes) => { let out = ''; for (let index = 0; index < bytes.length; index++) out += bytes[index].toString(16).padStart(2, '0'); return out; };
    const hexDecode = (text) => {
        const bytes = [];
        for (let index = 0; index + 1 < text.length + 1; index += 2) {
            if (index + 1 < text.length) bytes.push(parseInt(text.slice(index, index + 2), 16));
        }
        return bytes;
    };
    // UTF-8 without TextEncoder (absent in this QuickJS build): manual encode/decode.
    const utf8encode = (text) => {
        const bytes = [];
        for (let index = 0; index < text.length; index++) {
            let code = text.charCodeAt(index);
            if (code >= 0xd800 && code <= 0xdbff && index + 1 < text.length) {
                const low = text.charCodeAt(index + 1);
                if (low >= 0xdc00 && low <= 0xdfff) {
                    code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                    index++;
                }
            }
            if (code < 0x80) bytes.push(code);
            else if (code < 0x800) bytes.push(0xc0 | (code >> 6), 0x80 | (code & 63));
            else if (code < 0x10000) bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
            else bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 63), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
        }
        return bytes;
    };
    const utf8decode = (bytes) => {
        let out = '';
        for (let index = 0; index < bytes.length;) {
            const first = bytes[index];
            let code;
            if (first < 0x80) { code = first; index += 1; }
            else if ((first & 0xe0) === 0xc0) { code = ((first & 31) << 6) | (bytes[index + 1] & 63); index += 2; }
            else if ((first & 0xf0) === 0xe0) { code = ((first & 15) << 12) | ((bytes[index + 1] & 63) << 6) | (bytes[index + 2] & 63); index += 3; }
            else { code = ((first & 7) << 18) | ((bytes[index + 1] & 63) << 12) | ((bytes[index + 2] & 63) << 6) | (bytes[index + 3] & 63); index += 4; }
            if (code < 0x10000) out += String.fromCharCode(code);
            else {
                code -= 0x10000;
                out += String.fromCharCode(0xd800 + (code >> 10), 0xdc00 + (code & 1023));
            }
        }
        return out;
    };

    /* --- Buffer: the subset sources use (from/toString/byteLength/concat, base64/hex/utf8) --- */
    class Buffer {
        constructor(bytes) {
            this._bytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
            this.length = this._bytes.length;
            // Node's Buffer is a Uint8Array: web constructors and mod code read it as an
            // array-like. The proxy exposes the backing bytes at numeric indexes without
            // copying multi-megabyte track buffers into per-index properties.
            return new Proxy(this, {
                get(target, property, receiver) {
                    if (typeof property === 'string' && /^(0|[1-9]\d*)$/.test(property)) {
                        return target._bytes[Number(property)];
                    }
                    return Reflect.get(target, property, receiver);
                },
                set(target, property, value, receiver) {
                    if (typeof property === 'string' && /^(0|[1-9]\d*)$/.test(property)) {
                        target._bytes[Number(property)] = value & 0xff;
                        return true;
                    }
                    return Reflect.set(target, property, value, receiver);
                },
            });
        }
        static bytesOf(value, encoding) {
            if (value instanceof Buffer) return value._bytes.slice();
            if (Array.isArray(value)) return new Uint8Array(value);
            if (value instanceof ArrayBuffer) return new Uint8Array(value.slice(0));
            if (typeof ArrayBuffer !== 'undefined' && ArrayBuffer.isView && ArrayBuffer.isView(value)) {
                return new Uint8Array(value.buffer, value.byteOffset, value.byteLength).slice();
            }
            if (value !== null && typeof value === 'object' && typeof value.length === 'number') {
                const bytes = new Uint8Array(value.length);
                for (let index = 0; index < value.length; index++) bytes[index] = (value[index] || 0) & 0xff;
                return bytes;
            }
            const text = String(value);
            switch ((encoding || 'utf8').toLowerCase()) {
                case 'base64': return new Uint8Array(b64decode(text));
                case 'hex': return new Uint8Array(hexDecode(text));
                case 'utf8':
                case 'utf-8': return new Uint8Array(utf8encode(text));
                case 'binary':
                case 'latin1': {
                    const bytes = new Uint8Array(text.length);
                    for (let index = 0; index < text.length; index++) bytes[index] = text.charCodeAt(index) & 0xff;
                    return bytes;
                }
                default: throw new Error(`Unknown encoding: ${encoding}`);
            }
        }
        static from(value, encoding) {
            return new Buffer(Buffer.bytesOf(value, encoding));
        }
        static alloc(size, fill = 0) {
            const bytes = new Uint8Array(Math.max(0, Number(size) || 0));
            if (typeof fill === 'number' && fill !== 0) bytes.fill(fill & 0xff);
            return new Buffer(bytes);
        }
        static byteLength(text, encoding) {
            return Buffer.from(String(text), encoding || 'utf8').length;
        }
        static concat(list) {
            const parts = list.map((item) => Buffer.bytesOf(item));
            const total = parts.reduce((sum, part) => sum + part.length, 0);
            const bytes = new Uint8Array(total);
            let at = 0;
            for (const part of parts) {
                bytes.set(part, at);
                at += part.length;
            }
            return new Buffer(bytes);
        }
        static isBuffer(value) { return value instanceof Buffer; }
        toString(encoding, start = 0, end = this.length) {
            const bytes = this._bytes.subarray(start, end);
            switch ((encoding || 'utf8').toLowerCase()) {
                case 'base64': return b64encode(bytes);
                case 'hex': return hexEncode(bytes);
                case 'binary':
                case 'latin1': {
                    let out = '';
                    for (let index = 0; index < bytes.length; index++) out += String.fromCharCode(bytes[index]);
                    return out;
                }
                default: return utf8decode(bytes);
            }
        }
        slice(start, end) { return new Buffer(this._bytes.slice(start, end)); }
        subarray(start = 0, end = this.length) { return new Buffer(this._bytes.slice(start, end)); }
        set(source, offset = 0) {
            this._bytes.set(Buffer.bytesOf(source), offset);
        }
        indexOf(value) {
            if (typeof value === 'number') return this._bytes.indexOf(value & 0xff);
            const needle = Buffer.bytesOf(value);
            if (needle.length === 0) return 0;
            outer: for (let index = 0; index + needle.length <= this.length; index++) {
                for (let at = 0; at < needle.length; at++) if (this._bytes[index + at] !== needle[at]) continue outer;
                return index;
            }
            return -1;
        }
        [Symbol.iterator]() { return this._bytes[Symbol.iterator](); }
    }
    globalThis.Buffer = Buffer;

    /* --- crypto: createHash and randomBytes, backed by the host one-shot --- */
    // Pure-JS sha1: youtubei.js hashes player ids with createHash('sha1') (its node platform
    // shim), so the exact digest semantics matter; implementation follows FIPS 180-1.
    const sha1Bytes = (bytes) => {
        const rotl = (x, n) => ((x << n) | (x >>> (32 - n))) >>> 0;
        const padded = bytes.slice();
        const bitLen = bytes.length * 8;
        padded.push(0x80);
        while (padded.length % 64 !== 56) padded.push(0);
        for (let shift = 56; shift >= 0; shift -= 8) padded.push((bitLen / Math.pow(2, shift)) & 0xff);
        let h0 = 0x67452301, h1 = 0xefcdab89, h2 = 0x98badcfe, h3 = 0x10325476, h4 = 0xc3d2e1f0;
        for (let block = 0; block < padded.length; block += 64) {
            const w = new Array(80);
            for (let t = 0; t < 16; t++) w[t] = ((padded[block + t * 4] << 24) | (padded[block + t * 4 + 1] << 16) | (padded[block + t * 4 + 2] << 8) | padded[block + t * 4 + 3]) >>> 0;
            for (let t = 16; t < 80; t++) w[t] = rotl(w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16], 1);
            let a = h0, b = h1, c = h2, d = h3, e = h4;
            for (let t = 0; t < 80; t++) {
                const f = t < 20 ? (b & c) | (~b & d) : t < 40 ? b ^ c ^ d : t < 60 ? (b & c) | (b & d) | (c & d) : b ^ c ^ d;
                const k = t < 20 ? 0x5a827999 : t < 40 ? 0x6ed9eba1 : t < 60 ? 0x8f1bbcdc : 0xca62c1d6;
                const temp = (rotl(a, 5) + f + e + k + w[t]) >>> 0;
                e = d; d = c; c = rotl(b, 30); b = a; a = temp;
            }
            h0 = (h0 + a) >>> 0; h1 = (h1 + b) >>> 0; h2 = (h2 + c) >>> 0; h3 = (h3 + d) >>> 0; h4 = (h4 + e) >>> 0;
        }
        const out = [];
        for (const h of [h0, h1, h2, h3, h4]) for (let shift = 24; shift >= 0; shift -= 8) out.push((h >>> shift) & 0xff);
        return out;
    };
    const crypto = {
        createHash(algorithm) {
            if (algorithm === 'sha1') {
                const chunks = [];
                return {
                    update(data) { chunks.push(...Buffer.from(data)._bytes); return this; },
                    digest(encoding) {
                        const bytes = sha1Bytes(chunks);
                        return encoding === 'hex' ? hexEncode(bytes) : Buffer.from(bytes);
                    },
                };
            }
            if (algorithm !== 'sha256') throw new Error(`crypto.createHash: unsupported algorithm ${algorithm}`);
            const chunks = [];
            return {
                update(value, encoding) {
                    chunks.push(...Buffer.from(value, encoding || (typeof value === 'string' ? 'utf8' : undefined))._bytes);
                    return this;
                },
                digest(encoding) {
                    const hex = host('crypto', 'sha256', { hex: hexEncode(chunks) });
                    if (encoding === 'hex') return hex;
                    return Buffer.from(hex, 'hex');
                },
            };
        },
        randomBytes(size) {
            return Buffer.from(host('crypto', 'randomBytes', { size }), 'base64');
        },
        randomUUID() {
            // RFC 4122 version 4 layout over host randomness, Node's exact formatting.
            const raw = b64decode(host('crypto', 'randomBytes', { size: 16 }));
            raw[6] = (raw[6] & 0x0f) | 0x40;
            raw[8] = (raw[8] & 0x3f) | 0x80;
            const hex = hexEncode(raw);
            return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20, 32)}`;
        },
    };

    /* --- URL / URLSearchParams: the http(s) subset sources build with --- */
    class URLSearchParams {
        constructor(init) {
            this._pairs = [];
            if (typeof init === 'string') {
                const query = init.startsWith('?') ? init.slice(1) : init;
                for (const part of query.split('&')) {
                    if (!part) continue;
                    const split = part.indexOf('=');
                    const key = split < 0 ? part : part.slice(0, split);
                    const value = split < 0 ? '' : part.slice(split + 1);
                    this._pairs.push([this._dec(key), this._dec(value)]);
                }
            } else if (init && typeof init === 'object') {
                for (const [key, value] of Object.entries(init)) this.set(key, value);
            }
        }
        _enc(text) { return encodeURIComponent(text).replace(/%20/g, '+'); }
        _dec(text) {
            try { return decodeURIComponent(String(text).replace(/\+/g, ' ')); } catch { return String(text); }
        }
        set(key, value) {
            key = String(key);
            this._pairs = this._pairs.filter(([existing]) => existing !== key);
            this._pairs.push([key, String(value)]);
        }
        get(key) {
            const pair = this._pairs.find(([existing]) => existing === String(key));
            return pair ? pair[1] : null;
        }
        has(key) { return this.get(key) !== null; }
        append(key, value) { this._pairs.push([String(key), String(value)]); }
        delete(key) { this._pairs = this._pairs.filter(([existing]) => existing !== String(key)); }
        toString() { return this._pairs.map(([key, value]) => `${this._enc(key)}=${this._enc(value)}`).join('&'); }
    }
    globalThis.URLSearchParams = URLSearchParams;

    const HOST_PATTERN = /^(\[[0-9a-fA-F:]+\]|[A-Za-z0-9._~-]*)$/;
    class URL {
        constructor(input, base) {
            let text = String(input);
            if (base !== undefined) {
                const baseUrl = base instanceof URL ? base : new URL(base);
                if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(text)) {
                    if (text.startsWith('/')) {
                        text = `${baseUrl.protocol}//${baseUrl.host}${text}`;
                    } else {
                        const path = baseUrl.pathname.slice(0, baseUrl.pathname.lastIndexOf('/') + 1);
                        text = `${baseUrl.protocol}//${baseUrl.host}${path}${text}`;
                    }
                }
            }
            const match = /^([a-zA-Z][a-zA-Z0-9+.-]*):\/\/((?:([^:@/?#]*)(?::([^@/?#]*))?@)?([^/?#]*))?([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/.exec(text);
            if (!match) throw new TypeError(`Invalid URL: ${input}`);
            const protocol = match[1].toLowerCase() + ':';
            const authority = match[5] || '';
            if ((protocol === 'http:' || protocol === 'https:') && !authority) throw new TypeError(`Invalid URL: ${input}`);
            if (authority && !HOST_PATTERN.test(authority) && !authority.includes(':')) throw new TypeError(`Invalid URL: ${input}`);
            let hostname = authority;
            let port = '';
            const portSplit = authority.lastIndexOf(':');
            if (portSplit > 0 && !authority.includes(']')) {
                hostname = authority.slice(0, portSplit);
                port = authority.slice(portSplit + 1);
            } else if (authority.includes(']:')) {
                hostname = authority.slice(0, authority.indexOf(']') + 1);
                port = authority.slice(authority.indexOf(']') + 2);
            }
            this.protocol = protocol;
            this.username = match[3] || '';
            this.password = match[4] || '';
            this.hostname = hostname.toLowerCase();
            this.port = port;
            this.pathname = match[6] || (protocol === 'http:' || protocol === 'https:' ? '/' : '');
            this.hash = match[8] !== undefined && match[8] !== '' ? '#' + match[8] : '';
            // searchParams is the source of truth: whatwg-url resyncs the query string when a param changes.
            this.searchParams = new URLSearchParams(match[7] || '');
        }
        get host() { return this.port ? `${this.hostname}:${this.port}` : this.hostname; }
        get search() {
            const query = this.searchParams.toString();
            return query ? '?' + query : '';
        }
        set search(value) {
            this.searchParams = new URLSearchParams(String(value).replace(/^\?/, ''));
        }
        get origin() {
            if (this.protocol !== 'http:' && this.protocol !== 'https:') return 'null';
            return `${this.protocol}//${this.host}`;
        }
        get href() {
            const auth = this.username ? `${this.username}${this.password ? ':' + this.password : ''}@` : '';
            return `${this.protocol}//${auth}${this.host}${this.pathname}${this.search}${this.hash}`;
        }
        toString() { return this.href; }
    }
    globalThis.URL = URL;

    /* --- stream.Readable + Readable.toWeb: in-memory, pull-once --- */
    class Readable {
        constructor(bytes) {
            this._bytes = bytes || [];
            this._listeners = {};
        }
        static from(bytes) { return new Readable(Array.from(bytes)); }
        // Node constructs streams from sockets; here the body arrives whole, so the shim materializes it.
        static _fromBuffer(buffer) { return new Readable(Buffer.from(buffer)._bytes); }
        static toWeb(readable) {
            // A web ReadableStream stand-in: what Response keeps and the media dispatch drains.
            return { __readable: readable, __webStream: true };
        }
        on(event, listener) {
            (this._listeners[event] = this._listeners[event] || []).push(listener);
            return this;
        }
        pipe() { throw new Error('stream.pipe is not implemented in the Folium runtime'); }
    }
    const stream = { Readable };

    /* --- Response / fetch-body surface (the parts media handlers build and read) --- */
    class Headers {
        constructor(init) {
            this._map = new Map();
            if (!init) return;
            // Web spec: a Headers init is a sequence of pairs, another Headers, or a record.
            if (init instanceof Headers) {
                init.forEach((value, key) => this.append(key, value));
            } else if (Array.isArray(init)) {
                for (const [key, value] of init) this.append(key, value);
            } else {
                // Spec: record inits apply their keys in lexicographical order.
                for (const key of Object.keys(init).sort()) this.set(key, init[key]);
            }
        }
        // append preserves insertion order and repeats (Set-Cookie shape); get joins per spec.
        append(key, value) {
            key = String(key).toLowerCase();
            const existing = this._map.get(key);
            this._map.set(key, existing === undefined ? String(value) : `${existing}, ${value}`);
        }
        set(key, value) { this._map.set(String(key).toLowerCase(), String(value)); }
        get(key) { return this._map.get(String(key).toLowerCase()) ?? null; }
        has(key) { return this._map.has(String(key).toLowerCase()); }
        delete(key) { this._map.delete(String(key).toLowerCase()); }
        // Spec: iteration and serialization order are lexicographical by header name.
        entries() { return [...this._map.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))[Symbol.iterator](); }
        keys() { return [...this._map.keys()].sort()[Symbol.iterator](); }
        values() { return [...this._map.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)).map((pair) => pair[1])[Symbol.iterator](); }
        forEach(callback) { for (const [key, value] of this.entries()) callback(value, key, this); }
        [Symbol.iterator]() { return this.entries(); }
    }
    globalThis.Headers = Headers;

    const bodyBytes = (body) => {
        if (body === null || body === undefined) return [];
        if (body instanceof Buffer) return body._bytes.slice();
        if (typeof body === 'string') return utf8encode(body);
        if (body instanceof URLSearchParams) return utf8encode(body.toString());
        if (body && body.__formData) return body.serialize().bytes;
        if (body && body.__blob) return body._bytes.slice();
        if (body instanceof ArrayBuffer) return Array.from(new Uint8Array(body));
        if (typeof ArrayBuffer !== 'undefined' && ArrayBuffer.isView && ArrayBuffer.isView(body)) { const out = []; for (let i = 0; i < body.byteLength; i++) out.push(body[i]); return out; }
        if (body.__webStream && body.__readable) return body.__readable._bytes.slice();
        if (body instanceof Readable) return body._bytes.slice();
        if (Array.isArray(body)) return body.slice();
        return [];
    };
    const bodyMime = (body) => {
        if (typeof body === 'string') return 'text/plain;charset=UTF-8';
        if (body instanceof URLSearchParams) return 'application/x-www-form-urlencoded;charset=UTF-8';
        if (body && body.__formData) return `multipart/form-data; boundary=${body.boundary}`;
        if (body && body.__blob && body.type) return body.type;
        return null;
    };
    // Shared body-mixin semantics (web spec Body): one consumption, then bodyUsed.
    // Streaming bodies are consumed through their reader; in-memory bodies keep the compact
    // synchronous drain. This distinction is load-bearing for media-sized responses.
    const drainBodyAsync = async (body) => {
        if (!body || typeof body.getReader !== 'function') return drainBody(body);
        const reader = body.getReader();
        const parts = [];
        let total = 0;
        try {
            for (;;) {
                const piece = await reader.read();
                if (piece.done) break;
                const bytes = piece.value instanceof Uint8Array ? piece.value : new Uint8Array(bodyBytes(piece.value));
                parts.push(bytes);
                total += bytes.length;
            }
        } finally {
            try { reader.releaseLock(); } catch {}
        }
        const out = new Uint8Array(total);
        let at = 0;
        for (const part of parts) {
            out.set(part, at);
            at += part.length;
        }
        return out;
    };
    const bodyMixin = (cls) => {
        cls.prototype.arrayBuffer = async function () {
            if (this.bodyUsed) throw new TypeError('Body has already been consumed');
            this.bodyUsed = true;
            const bytes = await drainBodyAsync(this._body);
            return (bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes)).buffer;
        };
        cls.prototype.text = async function () {
            if (this.bodyUsed) throw new TypeError('Body has already been consumed');
            this.bodyUsed = true;
            return utf8decode(await drainBodyAsync(this._body));
        };
        cls.prototype.json = async function () { return JSON.parse(await this.text()); };
    };
    class Response {
        constructor(body, init) {
            init = init || {};
            this.type = 'default';
            this.url = '';
            this.status = init.status === undefined ? 200 : init.status;
            this.statusText = init.statusText || '';
            this.headers = new Headers(init.headers);
            this._body = body === null || body === undefined ? null : body;
            this.bodyUsed = false;
            this.ok = this.status >= 200 && this.status < 300;
            this.redirected = false;
        }
        clone() {
            const copy = new Response(this._body, { status: this.status, statusText: this.statusText, headers: this.headers });
            copy.url = this.url;
            copy.type = this.type;
            copy.redirected = this.redirected;
            return copy;
        }
        get body() {
            // Web spec: any non-null body is exposed as a ReadableStream, however it was constructed.
            // A response constructed around an existing stream keeps that exact stream rather than
            // draining it — media bodies must stay lazy end to end.
            if (this._body === null || this._body === undefined) return null;
            if (this._body.__webStream) return this._body;
            if (typeof this._body.getReader === 'function') return this._body;
            if (!this._bodyStream) {
                const bytes = drainBody(this._body);
                this._bodyStream = new globalThis.ReadableStream({
                    start(controller) {
                        if (bytes.length) controller.enqueue(new Uint8Array(bytes));
                        controller.close();
                    },
                });
                this._bodyStream.__readable = { _bytes: bytes };
                this._bodyStream.__webStream = true;
            }
            return this._bodyStream;
        }
        static error() {
            const response = new Response(null, { status: 0 });
            response.type = 'error';
            return response;
        }
        static redirect(url, status) {
            if (![301, 302, 303, 307, 308].includes(status)) throw new RangeError('Invalid redirect status');
            const response = new Response(null, { status });
            response.headers.set('location', String(url));
            return response;
        }
        static json(data, init) {
            const response = new Response(JSON.stringify(data), init);
            if (!response.headers.has('content-type')) response.headers.set('content-type', 'application/json');
            return response;
        }
    }
    bodyMixin(Response);
    globalThis.Response = Response;

    class Request {
        constructor(input, init) {
            init = init || {};
            const base = input instanceof Request ? input : null;
            const url = base ? base.url : String(input instanceof URL ? input.href : input);
            this.url = new URL(url).href;
            this.method = String(init.method || (base && base.method) || 'GET').toUpperCase();
            this.headers = new Headers(base ? base.headers : undefined);
            if (init.headers) new Headers(init.headers).forEach((value, key) => this.headers.set(key, value));
            this.signal = init.signal || (base && base.signal) || null;
            this.credentials = init.credentials || (base && base.credentials) || 'same-origin';
            this.mode = init.mode || (base && base.mode) || 'cors';
            this.redirect = init.redirect || (base && base.redirect) || 'follow';
            const body = init.body !== undefined ? init.body : (base ? base._body : null);
            this._body = body === undefined ? null : body;
            this.bodyUsed = false;
            if ((this.method === 'GET' || this.method === 'HEAD') && this._body !== null) throw new TypeError('Request with GET/HEAD cannot have a body');
            const mime = bodyMime(this._body);
            if (mime && !this.headers.has('content-type')) this.headers.set('content-type', mime);
        }
        clone() { return new Request(this, {}); }
    }
    bodyMixin(Request);
    globalThis.Request = Request;

    class Blob {
        constructor(parts, options) {
            this.__blob = true;
            options = options || {};
            this.type = String(options.type || '').toLowerCase();
            this._bytes = [];
            for (const part of parts || []) this._bytes.push(...bodyBytes(part));
        }
        get size() { return this._bytes.length; }
        async arrayBuffer() { return new Uint8Array(this._bytes).buffer; }
        async text() { return utf8decode(this._bytes); }
        slice(start, end, type) {
            const sliced = new Blob([], { type: type || this.type });
            sliced._bytes = this._bytes.slice(start === undefined ? 0 : start, end);
            return sliced;
        }
    }
    globalThis.Blob = globalThis.Blob || Blob;

    class File extends Blob {
        constructor(bits, name, options) {
            super(bits, options);
            this.name = String(name);
            this.lastModified = options && options.lastModified || Date.now();
        }
    }
    globalThis.File = globalThis.File || File;

    class FormData {
        constructor() {
            this.__formData = true;
            this._entries = [];
            this.boundary = `----formdata-ful-${Math.floor(Math.random() * 1e16).toString(16)}${Date.now().toString(16)}`;
        }
        append(name, value, filename) {
            if (value instanceof Blob) {
                this._entries.push({ name: String(name), blob: value, filename: filename || (value instanceof File ? value.name : 'blob') });
            } else {
                this._entries.push({ name: String(name), value: String(value) });
            }
        }
        set(name, value, filename) {
            this.delete(name);
            this.append(name, value, filename);
        }
        get(name) { const entry = this._entries.find((item) => item.name === name); return entry ? (entry.blob !== undefined ? entry.blob : entry.value) : null; }
        getAll(name) { return this._entries.filter((item) => item.name === name).map((item) => item.blob !== undefined ? item.blob : item.value); }
        has(name) { return this._entries.some((item) => item.name === name); }
        delete(name) { this._entries = this._entries.filter((item) => item.name !== name); }
        entries() { return this._entries.map((item) => [item.name, item.blob !== undefined ? item.blob : item.value])[Symbol.iterator](); }
        keys() { return this._entries.map((item) => item.name)[Symbol.iterator](); }
        values() { return this._entries.map((item) => item.blob !== undefined ? item.blob : item.value)[Symbol.iterator](); }
        forEach(callback) { for (const pair of this.entries()) callback(pair[1], pair[0], this); }
        [Symbol.iterator]() { return this.entries(); }
        serialize() {
            const bytes = [];
            const write = (text) => { for (const byte of utf8encode(text)) bytes.push(byte); };
            for (const entry of this._entries) {
                write(`--${this.boundary}\r\n`);
                if (entry.blob !== undefined) {
                    write(`Content-Disposition: form-data; name="${entry.name}"; filename="${entry.filename}"\r\n`);
                    write(`Content-Type: ${entry.blob.type || 'application/octet-stream'}\r\n\r\n`);
                    bytes.push(...entry.blob._bytes);
                    write('\r\n');
                } else {
                    write(`Content-Disposition: form-data; name="${entry.name}"\r\n\r\n${entry.value}\r\n`);
                }
            }
            write(`--${this.boundary}--\r\n`);
            return { bytes, contentType: `multipart/form-data; boundary=${this.boundary}` };
        }
    }
    globalThis.FormData = globalThis.FormData || FormData;

    // Global fetch with undici semantics over the synchronous host transport: input is a
    // string, URL, or Request; the promise resolves with a spec-shaped Response. youtubei.js's
    // node platform captures this at module-evaluation time, so it must exist before vendor ESM loads.
    const webFetch = (input, init) => new Promise((resolve, reject) => {
        let request;
        try {
            request = input instanceof Request && init === undefined ? input : new Request(input, init);
        } catch (error) {
            reject(error);
            return;
        }
        const bytes = bodyBytes(request._body);
        const headers = {};
        request.headers.forEach((value, key) => { headers[key] = value; });
        let result;
        try {
            result = host('net', 'request', {
                url: request.url,
                method: request.method,
                headers,
                bodyBase64: bytes.length ? b64encode(bytes) : null,
                timeoutMs: 0,
                rejectUnauthorized: true,
                session: null,
            });
        } catch (error) {
            reject(error instanceof Error ? error : new Error(String(error)));
            return;
        }
        const response = new Response(Buffer.from(result.bodyBase64 || '', 'base64'), {
            status: result.status,
            statusText: result.statusText || '',
            headers: result.headers || {},
        });
        response.url = request.url;
        response.type = 'basic';
        response.redirected = !!result.redirected;
        resolve(response);
    });
    globalThis.fetch = globalThis.fetch || webFetch;


    function drainBody(body) {
        if (body === null || body === undefined) return [];
        if (body instanceof Buffer) return body._bytes.slice();
        if (typeof body === 'string') return utf8encode(body);
        if (body.__webStream && body.__readable) return body.__readable._bytes.slice();
        if (body instanceof Readable) return body._bytes.slice();
        if (Array.isArray(body)) return body.slice();
        return [];
    }
    globalThis.__drainBody = drainBody;
    globalThis.__utf8decode = utf8decode;
    globalThis.__utf8encode = utf8encode;

    /* --- http/https: ClientRequest over the synchronous host transport --- */
    const makeTransport = (scheme) => {
        const request = (url, options, callback) => {
            if (typeof options === 'function') {
                callback = options;
                options = {};
            }
            options = options || {};
            const target = url instanceof URL ? url : new URL(String(url));
            const listeners = {};
            let ended = false;
            const bodyChunks = [];
            const clientRequest = {
                setTimeout() { return clientRequest; },
                on(event, listener) {
                    (listeners[event] = listeners[event] || []).push(listener);
                    return clientRequest;
                },
                once(event, listener) { return clientRequest.on(event, listener); },
                write(chunk) { bodyChunks.push(...Buffer.from(chunk)._bytes); },
                destroy(error) {
                    if (listeners.error) listeners.error.forEach((listener) => listener(error || new Error('request destroyed')));
                },
                end(chunk) {
                    if (ended) return;
                    ended = true;
                    if (chunk) clientRequest.write(chunk);
                    let result;
                    try {
                        result = host('net', 'request', {
                            url: target.href,
                            method: options.method || 'GET',
                            headers: options.headers || {},
                            bodyBase64: bodyChunks.length ? b64encode(bodyChunks) : null,
                            timeoutMs: options.timeout || 0,
                            rejectUnauthorized: options.rejectUnauthorized !== false,
                            session: typeof options.session === 'string' ? options.session : null,
                        });
                    } catch (error) {
                        if (listeners.error) listeners.error.forEach((listener) => listener(error));
                        return;
                    }
                    const response = new Readable(result.bodyBase64 ? b64decode(result.bodyBase64) : []);
                    response.statusCode = result.status;
                    response.statusMessage = result.statusText || '';
                    response.headers = result.headers || {};
                    if (callback) callback(response);
                    // Node streams flow once a data listener attaches; the body is in memory here, so it
                    // flushes right after the response callback has registered its listeners: every data
                    // listener sees the whole buffer as one chunk, then end fires. Ordering per consumer is
                    // preserved (data before end); chunking is a transport detail the contract does not use.
                    const dataListeners = response._listeners.data || [];
                    if (dataListeners.length) {
                        const chunk = Buffer.from(response._bytes);
                        dataListeners.forEach((listener) => listener(chunk));
                        (response._listeners.end || []).forEach((listener) => listener());
                    }
                },
            };
            return clientRequest;
        };
        return { request };
    };
    const http = makeTransport('http:');
    const https = makeTransport('https:');

    /* --- timers: a minimal queue the engine drains through __mainTick --- */
    const timers = new Map();
    let nextTimerId = 1;
    globalThis.setTimeout = (callback, delay, ...args) => {
        if (typeof callback !== 'function') return 0;
        const id = nextTimerId++;
        timers.set(id, { at: Date.now() + Math.max(0, Number(delay) || 0), callback, args, interval: 0 });
        return id;
    };
    globalThis.setInterval = (callback, delay, ...args) => {
        if (typeof callback !== 'function') return 0;
        const id = nextTimerId++;
        timers.set(id, { at: Date.now() + Math.max(0, Number(delay) || 0), callback, args, interval: Math.max(1, Number(delay) || 1) });
        return id;
    };
    globalThis.clearTimeout = (id) => { timers.delete(id); };
    globalThis.clearInterval = (id) => { timers.delete(id); };
    globalThis.__mainTick = (nowMs) => {
        const errors = [];
        for (const [id, timer] of Array.from(timers.entries())) {
            if (timer.at > nowMs) continue;
            if (timer.interval) {
                timer.at = nowMs + timer.interval;
            } else {
                timers.delete(id);
            }
            try {
                timer.callback(...timer.args);
            } catch (error) {
                errors.push(String(error && error.message || error));
            }
        }
        return JSON.stringify({ errors });
    };
    if (typeof Date.now !== 'function') throw new Error('Date.now missing');

    /* --- console: through the mod log --- */
    const consoleOf = (level) => (...args) => {
        try {
            host('log', level, { message: args.map((value) => (typeof value === 'string' ? value : String(value))).join(' ') });
        } catch { /* logging never breaks a mod */ }
    };
    globalThis.console = {
        log: consoleOf('info'),
        info: consoleOf('info'),
        warn: consoleOf('warn'),
        error: consoleOf('error'),
        debug: consoleOf('debug'),
    };

    /* node:path — POSIX-flavoured enough for the mod-side path joining ytm does.
       Windows separators are irrelevant: mod paths are virtual (files service). */
    const normalizeParts = (segments, absolute) => {
        const out = [];
        for (const seg of segments) {
            for (const part of String(seg).split('/')) {
                if (part === '' || part === '.') continue;
                if (part === '..') { if (out.length && out[out.length - 1] !== '..') out.pop(); else if (!absolute) out.push('..'); }
                else out.push(part);
            }
        }
        return out;
    };
    const path = {
        join: (...segs) => normalizeParts(segs.filter((s) => s), false).join('/') || '.',
        resolve: (...segs) => '/' + normalizeParts(segs.filter((s) => s), true).join('/'),
        normalize: (p) => { const abs = String(p).startsWith('/'); return (abs ? '/' : '') + normalizeParts([p], abs).join('/') || '.'; },
        dirname: (p) => { const parts = normalizeParts([p], String(p).startsWith('/')); parts.pop(); return (String(p).startsWith('/') ? '/' : '') + parts.join('/') || (String(p).startsWith('/') ? '/' : '.'); },
        basename: (p, ext) => { const b = String(p).split('/').pop() || ''; return ext && b.endsWith(ext) ? b.slice(0, -ext.length) : b; },
        extname: (p) => { const b = String(p).split('/').pop() || ''; const i = b.lastIndexOf('.'); return i > 0 ? b.slice(i) : ''; },
        sep: '/',
    };

    /* node:async_hooks — single-threaded store: correct for synchronous run()
       sections; async continuations keep whatever store was current at schedule
       time, which matches how ytm uses it (scoping request metadata). */
    class AsyncLocalStorage {
        constructor() { this._store = undefined; }
        getStore() { return this._store; }
        run(store, fn, ...args) {
            const prev = this._store;
            this._store = store;
            try { return fn(...args); } finally { this._store = prev; }
        }
        enterWith(store) { this._store = store; }
        disable() { this._store = undefined; }
    }

    /* node:child_process / node:fs — ytm requires both at module scope but only
       exercises them on sign-in and cache-janitor paths. Methods exist so the
       module loads; invoking one throws the sandbox error at the use site. */
    const unsupported = (what) => () => { throw new Error(`${what}: unavailable to Folium mains`); };
    const childProcessShim = { spawn: unsupported('child_process.spawn'), execFile: unsupported('child_process.execFile'), exec: unsupported('child_process.exec') };

    /* Text encoding + base64 + microtask/abort globals youtubei.js uses as
       web-platform builtins (Node ships them all globally; this QuickJS does
       not). The utf8 codecs above are the proven in-file implementations. */
    globalThis.TextEncoder = globalThis.TextEncoder || class TextEncoder {
        encode(text) { return Uint8Array.from(utf8encode(String(text ?? ''))); }
        encodeInto(text, dest) {
            const bytes = utf8encode(String(text ?? ''));
            const count = Math.min(bytes.length, dest.length);
            for (let i = 0; i < count; i++) dest[i] = bytes[i];
            return { read: count, written: count };
        }
    };
    globalThis.TextDecoder = globalThis.TextDecoder || class TextDecoder {
        constructor(label) { this.encoding = label || 'utf-8'; }
        decode(bytes) {
            if (!bytes) return '';
            const array = bytes instanceof ArrayBuffer ? Array.from(new Uint8Array(bytes)) : Array.from(bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength));
            return utf8decode(array);
        }
    };
    globalThis.btoa = globalThis.btoa || ((text) => b64encode(Array.from(String(text)).map((ch) => ch.charCodeAt(0) & 0xff)));
    globalThis.atob = globalThis.atob || ((text) => b64decode(String(text)).map((byte) => String.fromCharCode(byte)).join(''));
    globalThis.queueMicrotask = globalThis.queueMicrotask || ((fn) => Promise.resolve().then(fn));
    // structuredClone per the HTML structured-serialize algorithm, sized to the data types the
    // vendor parser clones (AST nodes: plain objects, arrays, primitives — plus the spec'd builtin
    // types). Cycles are preserved through a memo exactly as the spec's memory map; functions,
    // symbols and host objects throw a DataCloneError-named error as Node does. Getters, property
    // descriptors and non-enumerable keys are not reproduced — spec plain-data semantics.
    if (!globalThis.structuredClone) {
        globalThis.structuredClone = function structuredClone(value) {
            const memory = new Map();
            const fail = () => { const error = new Error('The object could not be cloned.'); error.name = 'DataCloneError'; throw error; };
            const clone = (input) => {
                if (input === null || typeof input !== 'object') {
                    if (typeof input === 'function' || typeof input === 'symbol') fail();
                    return input;
                }
                if (memory.has(input)) return memory.get(input);
                if (input instanceof Date) return new Date(input.getTime());
                if (input instanceof RegExp) { const copy = new RegExp(input.source, input.flags); copy.lastIndex = input.lastIndex; return copy; }
                if (input instanceof ArrayBuffer) return input.slice(0);
                if (ArrayBuffer.isView(input)) {
                    if (input instanceof DataView) return new DataView(clone(input.buffer), input.byteOffset, input.byteLength);
                    return new input.constructor(clone(input.buffer), input.byteOffset, input.length);
                }
                if (input instanceof Map) {
                    const copy = new Map();
                    memory.set(input, copy);
                    for (const [key, entry] of input) copy.set(clone(key), clone(entry));
                    return copy;
                }
                if (input instanceof Set) {
                    const copy = new Set();
                    memory.set(input, copy);
                    for (const entry of input) copy.add(clone(entry));
                    return copy;
                }
                if (input instanceof Error) {
                    const copy = new input.constructor(input.message);
                    copy.name = input.name;
                    memory.set(input, copy);
                    return copy;
                }
                if (Array.isArray(input)) {
                    const copy = [];
                    memory.set(input, copy);
                    // index assignment preserves holes exactly (for..of would materialize them as undefined)
                    for (let index = 0; index < input.length; index++) if (index in input) copy[index] = clone(input[index]);
                    copy.length = input.length;
                    return copy;
                }
                const proto = Object.getPrototypeOf(input);
                if (proto !== Object.prototype && proto !== null) fail();
                const copy = {};
                memory.set(input, copy);
                for (const key of Object.keys(input)) copy[key] = clone(input[key]);
                return copy;
            };
            return clone(value);
        };
    }
    if (!globalThis.AbortController) {
        class AbortSignalShim {
            constructor() { this.aborted = false; this._listeners = new Set(); }
            addEventListener(type, listener) { if (type === 'abort' && typeof listener === 'function') this._listeners.add(listener); }
            removeEventListener(type, listener) { this._listeners.delete(listener); }
            dispatchEvent() { for (const listener of [...this._listeners]) { try { listener.call(this); } catch {} } return true; }
        }
        // Upstream statics (Node truth): timeout(ms) aborts with a TimeoutError-named reason,
        // abort(reason) starts aborted, any(signals) follows the first source to abort.
        const abortNow = (signal, reason) => {
            if (signal.aborted) return;
            signal.aborted = true;
            signal.reason = reason;
            signal.dispatchEvent();
            if (typeof signal.onabort === 'function') signal.onabort();
        };
        AbortSignalShim.abort = (reason) => {
            const signal = new AbortSignalShim();
            abortNow(signal, reason);
            return signal;
        };
        AbortSignalShim.timeout = (ms) => {
            const signal = new AbortSignalShim();
            setTimeout(() => {
                const error = new Error('The operation timed out');
                error.name = 'TimeoutError';
                abortNow(signal, error);
            }, Number(ms) || 0);
            return signal;
        };
        AbortSignalShim.any = (signals) => {
            const signal = new AbortSignalShim();
            for (const source of signals || []) {
                if (!source) continue;
                if (source.aborted) {
                    abortNow(signal, source.reason);
                    return signal;
                }
                source.addEventListener('abort', () => abortNow(signal, source.reason));
            }
            return signal;
        };
        AbortSignalShim.prototype.throwIfAborted = function () {
            if (this.aborted) throw this.reason instanceof Error ? this.reason : new Error(String(this.reason ?? 'AbortError'));
        };
        globalThis.AbortSignal = AbortSignalShim;
        globalThis.AbortController = class AbortController {
            constructor() { this.signal = new AbortSignalShim(); this.signal.aborted = false; }
            abort(reason) {
                if (this.signal.aborted) return;
                this.signal.aborted = true;
                this.signal.reason = reason;
                this.signal.dispatchEvent(new Event('abort'));
                if (typeof this.signal.onabort === 'function') this.signal.onabort();
            }
        };
    }

    /* Web event primitives — youtubei.js's session/emitter machinery is
       written against DOM events even in Node (Node 15+ ships them globally).
       Compact but honest: type/detail, listener capture ignored, once/passive
       honoured shallowly. */
    class FoliumEvent {
        constructor(type, init) {
            this.type = String(type);
            this.detail = init && typeof init === 'object' ? init.detail : undefined;
            this.bubbles = Boolean(init && init.bubbles);
            this.defaultPrevented = false;
        }
        preventDefault() { this.defaultPrevented = true; }
        stopPropagation() {}
    }
    class FoliumCustomEvent extends FoliumEvent {}
    class FoliumEventTarget {
        constructor() { this._listeners = new Map(); }
        addEventListener(type, listener) {
            if (typeof listener !== 'function') return;
            if (!this._listeners.has(type)) this._listeners.set(type, new Set());
            this._listeners.get(type).add(listener);
        }
        removeEventListener(type, listener) { this._listeners.get(type)?.delete(listener); }
        dispatchEvent(event) {
            event.target = this;
            for (const listener of [...(this._listeners.get(event.type) ?? [])]) {
                try { listener.call(this, event); } catch { /* listener faults stay in-page */ }
            }
            return !event.defaultPrevented;
        }
    }
    globalThis.Event = globalThis.Event || FoliumEvent;
    globalThis.CustomEvent = globalThis.CustomEvent || FoliumCustomEvent;
    globalThis.EventTarget = globalThis.EventTarget || FoliumEventTarget;

    /* process — the mod reads platform/env for browser sign-in paths and
       versions.chrome to build its desktop UA. Credentials flows are out of
       scope in the sandbox, but the UA is load-bearing for playback. */
    /* Intl — this QuickJS build ships no ICU. youtubei.js formats numbers and
       dates for YouTube locale params; pass-through formatters keep the shape
       (upstream values are ASCII-safe in these paths). */
    if (!globalThis.Intl) {
        const passthrough = {
            format: (value) => String(value),
            formatToParts: (value) => [{ type: 'integer', value: String(value) }],
            resolvedOptions: () => ({ locale: 'en' }),
        };
        const intlFactory = (methods) => {
            const ctor = function () { return methods(); };
            ctor.supportedLocalesOf = () => ['en'];
            return ctor;
        };
        globalThis.Intl = {
            NumberFormat: intlFactory(() => ({ format: (v) => String(v), formatToParts: (v) => [{ type: 'integer', value: String(v) }], resolvedOptions: () => ({ locale: 'en' }) })),
            DateTimeFormat: intlFactory(() => ({ format: (d) => new Date(d).toISOString(), formatToParts: (d) => [{ type: 'literal', value: new Date(d).toISOString() }], resolvedOptions: () => ({ locale: 'en' }) })),
            Collator: intlFactory(() => ({ compare: (a, b) => (String(a) < String(b) ? -1 : String(a) > String(b) ? 1 : 0), resolvedOptions: () => ({ locale: 'en' }) })),
            ListFormat: intlFactory(() => ({ format: (items) => (items ?? []).join(', ') })),
        };
    }

    globalThis.__dirname = globalThis.__dirname || '/';
    globalThis.__filename = globalThis.__filename || '/index.cjs';

    globalThis.process = {
        platform: 'win32',
        env: {},
        versions: { node: '22.0.0', chrome: '131.0.6778.0' },
        kill: (() => { throw new Error('process.kill: unavailable to Folium mains'); }),
        nextTick: (fn, ...args) => Promise.resolve().then(() => fn(...args)),
        cwd: () => '/',
    };

    /* require() of the node builtins this layer implements. */
    globalThis.__nodeBuiltin = (name) => {
        if (typeof name === 'string' && name.startsWith('node:')) name = name.slice(5);
        switch (name) {
            case 'crypto': return crypto;
            case 'buffer': return { Buffer };
            case 'http': return http;
            case 'https': return https;
            case 'stream': return stream;
            case 'url': return { URL, URLSearchParams, fileURLToPath: (u) => { const x = String(u); return x.startsWith('file://') ? x.slice(7) : x; }, pathToFileURL: (p) => 'file://' + String(p) };
            case 'path': return path;
            case 'async_hooks': return { AsyncLocalStorage };
            case 'child_process': return childProcessShim;
            case 'fs': return globalThis.__foliumShimFs || null;
            case 'fs/promises': return (globalThis.__foliumShimFs || {}).promises || null;
            case 'stream/web': return globalThis.__foliumShimStreamWeb || null;
            case 'module': return globalThis.__foliumShimModule || null;
            case 'os': return globalThis.__foliumShimOs || null;
            default: return null;
        }
    };
})();
