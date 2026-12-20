// main_bootstrap.js — the api object a Folium main entry is activated with, the CommonJS loader that
// loads it, and the activation lifecycle of electron/modSystem/nodeEntry.cjs, ported onto the host
// bridge `__modhostInvoke`. Runs in the main-entry QuickJS context after node_shims.js.
'use strict';
(function () {
    const host = (service, action, payload) => {
        const text = __modhostInvoke(service, action, JSON.stringify(payload === undefined ? null : payload));
        const envelope = JSON.parse(text);
        if (envelope && envelope.ok === false) {
            const error = new Error(envelope.error && envelope.error.message ? envelope.error.message : String(envelope.error));
            if (envelope.error && envelope.error.code) error.code = envelope.error.code;
            throw error;
        }
        return envelope ? envelope.result : undefined;
    };

    // `__mainSetup(json)` receives: { id, manifest, permissions, isSource, secretsSlots, hostInfo,
    // legacyStoreKeys, locale } — the context upstream's createModApi/createSourceApi close over.
    let INFO = null;

    /* ---------- CommonJS loader, confined to the mod root ---------- */
    // require(esm) namespaces land here: the native loader (__esmRequireNative) evaluates the module
    // and stores its namespace under the resolved path. Presence is the cache — Node evaluates an ES
    // module once and hands every require the identical namespace object.
    globalThis.__esmRegistry = {};
    const moduleCache = new Map();
    const pathOf = (spec, parentDir) => {
        // Posix-style inside the virtual mod tree; segments are validated against the same rule the
        // host applies (no escapes), so the string the host resolves can never leave the root.
        let parts;
        if (spec.startsWith('/')) {
            parts = spec.split('/');
        } else {
            parts = (parentDir + '/' + spec).split('/');
        }
        const out = [];
        for (const part of parts) {
            if (part === '' || part === '.') continue;
            if (part === '..') {
                if (out.length === 0) throw new Error(`require: path escapes the mod directory: ${spec}`);
                out.pop();
                continue;
            }
            out.push(part);
        }
        return '/' + out.join('/');
    };
    const requireFrom = (parentDir) => {
        const require = (spec) => {
            const builtin = __nodeBuiltin(spec);
            if (builtin) return builtin;
            if (!spec.startsWith('./') && !spec.startsWith('../') && !spec.startsWith('/')) {
                throw new Error(`require: bare and privileged modules are unavailable to Folium mains: ${spec}`);
            }
            let resolved = pathOf(spec, parentDir);
            if (moduleCache.has(resolved)) return moduleCache.get(resolved).exports;
            // Node's resolution: exact file, then .js/.cjs/.json extension.
            const candidates = [resolved, resolved + '.js', resolved + '.cjs', resolved + '.json'];
            let source = null;
            let used = null;
            for (const candidate of candidates) {
                try {
                    source = host('files', 'read', { path: candidate });
                    used = candidate;
                    break;
                } catch { /* next candidate */ }
            }
            if (source === null) throw new Error(`Cannot find module '${spec}'`);
            // require(esm) (Node 22): .mjs files are not CommonJS-wrapped; the host compiles and
            // evaluates them as ES modules and hands back the namespace object. Vendor bundles
            // (vendor.<hash>.mjs) load this way.
            if (used.endsWith('.mjs')) {
                __esmRequireNative(used);
                return globalThis.__esmRegistry[used];
            }
            if (used.endsWith('.json')) {
                const parsed = JSON.parse(source);
                moduleCache.set(used, { exports: parsed });
                return parsed;
            }
            const module = { exports: {} };
            moduleCache.set(used, module);
            const dir = used.slice(0, used.lastIndexOf('/')) || '/';
            const wrapper = new Function(
                'exports', 'require', 'module', '__filename', '__dirname',
                source + '\n//# sourceURL=folium-main' + used,
            );
            wrapper(module.exports, requireFrom(dir), module, used, dir);
            moduleCache.set(used, module);
            return module.exports;
        };
        return require;
    };

    /* ---------- parseRange (upstream modProtocol.cjs parseRangeHeader) ---------- */
    const parseRange = (header, size) => {
        if (typeof header !== 'string') return null;
        const match = /^bytes=(\d*)-(\d*)$/.exec(header.trim());
        if (!match) return null;
        let [, startText, endText] = match;
        if (!startText && !endText) return null;
        let start;
        let end;
        if (startText) {
            start = parseInt(startText, 10);
            end = endText ? parseInt(endText, 10) : size - 1;
        } else {
            start = Math.max(0, size - parseInt(endText, 10));
            end = size - 1;
        }
        end = Math.min(end, size - 1);
        if (start > end || start >= size) return 'unsatisfiable';
        return { start, end };
    };

    /* ---------- lifecycle state ---------- */
    const disposers = [];
    const rpcHandlers = new Map();
    const mediaHandlers = new Map();
    const hooks = {
        beforeUnload: new Set(),
        beforeQuit: new Set(),
        playersOrphaned: new Set(),
        mainWindow: new Set(),
    };
    const secretSubscriptions = new Map();
    let unloaded = false;
    // 'none' | 'activating' | 'ready', upstream nodeEntry.cjs mainState.
    let mainState = 'none';
    const releaseCallbacks = [];

    const runDisposer = (disposer) => {
        try {
            const result = disposer();
            if (result && typeof result.then === 'function') result.catch(() => {});
        } catch (error) {
            try { host('log', 'error', { message: `deactivate handler failed: ${error && error.message || error}` }); } catch {}
        }
    };
    const registerDisposer = (disposer) => {
        if (typeof disposer !== 'function') throw new Error('onDispose requires a function');
        if (unloaded) {
            // Registered after the mod was deactivated: nothing drains the list again, so it runs now.
            runDisposer(disposer);
            return;
        }
        disposers.push(disposer);
    };
    const keep = (release) => {
        // sourceApi.cjs `keep`: the returned off-function also joins what the mod's unload releases.
        let active = true;
        const off = () => {
            if (!active) return;
            active = false;
            try { release(); } catch {}
        };
        releaseCallbacks.push(off);
        return off;
    };

    /* ---------- permission gate (upstream modApi.cjs) ---------- */
    const permissionDenied = (permission) => new Error(`permission-denied:${permission}`);
    const requirePermission = (permission) => {
        // Folium 2.0: a source mod's storage needs no filesystem.data; every other gate stays.
        const exempt = INFO.isSource && permission === 'filesystem.data';
        if (!exempt && !INFO.permissions.includes(permission)) throw permissionDenied(permission);
    };
    const guardedAsync = (permission, run) => (...args) => {
        try {
            requirePermission(permission);
        } catch (error) {
            return Promise.reject(error);
        }
        return run(...args);
    };

    /* ---------- api assembly ---------- */
    const RPC_NAME_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/;
    const MEDIA_NAME_PATTERN = /^[a-z0-9][a-z0-9-]{0,63}$/;
    const RPC_SEND_MAX_BYTES = 64 * 1024;
    const byteLength = (text) => Buffer.byteLength(text, 'utf8');
    const serializeRpcPayload = (payload) => {
        let json;
        try {
            json = JSON.stringify(payload === undefined ? null : payload);
        } catch {
            throw new Error('rpc payload must be JSON-serializable');
        }
        if (json === undefined) json = 'null';
        if (byteLength(json) > RPC_SEND_MAX_BYTES) throw new Error(`rpc-payload-too-large:${RPC_SEND_MAX_BYTES}`);
        return json;
    };

    const buildApi = () => {
        const storage = {
            get: guardedAsync('filesystem.data', (key) => host('storage', 'get', { key })),
            set: guardedAsync('filesystem.data', (key, value) => {
                if (value === undefined) return Promise.reject(new Error('storage value must be JSON-serializable (use delete to remove a key)'));
                return host('storage', 'set', { key, value });
            }),
            has: guardedAsync('filesystem.data', (key) => host('storage', 'has', { key })),
            delete: guardedAsync('filesystem.data', (key) => host('storage', 'delete', { key })),
            keys: guardedAsync('filesystem.data', () => host('storage', 'keys', {})),
            paths: Object.freeze({}),
        };
        // Lazy non-enumerable getters, per upstream: every read checks the permission.
        const pathsTarget = {};
        for (const name of ['data', 'cache']) {
            Object.defineProperty(pathsTarget, name, {
                get: () => {
                    requirePermission('filesystem.data');
                    return host('storage', 'path', { name });
                },
                enumerable: false,
            });
        }
        storage.paths = Object.freeze(pathsTarget);

        const userFolders = {};
        for (const name of ['documents', 'downloads', 'music', 'videos']) {
            Object.defineProperty(userFolders, name, {
                get: () => host('paths', 'userFolder', { name }),
                enumerable: true,
            });
        }

        const api = {
            manifest: deepFreezeClone(INFO.manifest),
            host: null, // below
            log: {
                info: (message, details) => host('log', 'info', { message: String(message), details: details ?? null }),
                warn: (message, details) => host('log', 'warn', { message: String(message), details: details ?? null }),
                error: (message, details) => host('log', 'error', { message: String(message), details: details ?? null }),
            },
            storage,
            secrets: Object.freeze({
                get: (key) => host('secrets', 'get', { key }),
                has: (key) => host('secrets', 'has', { key }),
                set: (key, value) => host('secrets', 'set', { key, value: value === undefined ? null : value }),
                subscribe: (listener) => {
                    if (typeof listener !== 'function') throw new TypeError('secrets.subscribe requires a listener function');
                    if (unloaded) return () => {};
                    const id = `sub-${secretSubscriptions.size + 1}-${Math.random()}`;
                    secretSubscriptions.set(id, listener);
                    return () => { secretSubscriptions.delete(id); };
                },
            }),
            paths: Object.freeze(userFolders),
            onDispose: registerDisposer,
            runtime: {
                getPlaybackSnapshot: () => {
                    requirePermission('playback.read');
                    return host('runtime', 'playbackSnapshot', {});
                },
            },
            rpc: {
                handle: (name, handler) => {
                    if (typeof name !== 'string' || !RPC_NAME_PATTERN.test(name)) {
                        throw new Error('rpc.handle requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/');
                    }
                    if (typeof handler !== 'function') throw new Error('rpc.handle requires a handler function');
                    if (rpcHandlers.has(name)) throw new Error(`duplicate rpc handler "${name}"`);
                    rpcHandlers.set(name, handler);
                },
                send: (name, payload) => {
                    if (typeof name !== 'string' || !RPC_NAME_PATTERN.test(name)) {
                        throw new Error('rpc.send requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/');
                    }
                    if (unloaded) return; // Once the mod stopped a message is dropped.
                    host('rpc', 'sendToClient', { name, json: serializeRpcPayload(payload) });
                },
            },
            render: {
                exportVideo: guardedAsync('render.export', (spec) => host('render', 'exportVideo', { spec: spec ?? null })),
            },
        };
        const hostInfo = deepFreezeClone(INFO.hostInfo);
        if (INFO.isSource) {
            // A source mod reads the host's language as it is at the call.
            const live = {};
            Object.assign(live, INFO.hostInfo);
            Object.defineProperty(live, 'locale', { get: () => host('host', 'locale', {}), enumerable: true });
            api.host = Object.freeze(live);
        } else {
            api.host = hostInfo;
        }
        if (INFO.isSource) Object.assign(api, sourceMembers());
        return api;
    };

    const deepFreezeClone = (value) => {
        const clone = value === undefined ? undefined : JSON.parse(JSON.stringify(value));
        const freeze = (item) => {
            if (item && typeof item === 'object') {
                Object.values(item).forEach(freeze);
                Object.freeze(item);
            }
            return item;
        };
        return freeze(clone);
    };

    /* ---------- source-only members (upstream sourceApi.cjs) ---------- */
    const sourceMembers = () => {
        const requireStoreKey = (key) => {
            if (!INFO.legacyStoreKeys.includes(key)) throw new Error(`legacy-key-not-claimed:${String(key)}`);
        };
        const members = {
            legacy: Object.freeze({
                store: Object.freeze({
                    get: (key) => { requireStoreKey(key); return host('legacy', 'get', { key }); },
                    set: (key, value) => {
                        requireStoreKey(key);
                        if (unloaded) return; // A request still on its way must not write the sign-in back.
                        host('legacy', 'set', { key, value: value === undefined ? null : value });
                    },
                    has: (key) => { requireStoreKey(key); return host('legacy', 'has', { key }); },
                    delete: (key) => {
                        requireStoreKey(key);
                        if (unloaded) return;
                        host('legacy', 'delete', { key });
                    },
                }),
            }),
            seal: Object.freeze({
                available: () => {
                    try { return Boolean(host('seal', 'available', {})); } catch { return false; }
                },
                seal: (text) => {
                    if (typeof text !== 'string') throw new TypeError('seal.seal requires a string');
                    return host('seal', 'seal', { text });
                },
                open: (sealed) => {
                    if (typeof sealed !== 'string') throw new TypeError('seal.open requires a base64 string');
                    return host('seal', 'open', { sealed });
                },
            }),
            cache: Object.freeze({
                dir: () => host('cache', 'dir', {}),
                requestPrune: (limitBytes) => host('cache', 'requestPrune', { limitBytes: limitBytes ?? null }),
                legacyDir: (name) => host('cache', 'legacyDir', { name: String(name) }),
                provideEntries: (provider) => {
                    if (!provider || typeof provider.list !== 'function') throw new TypeError('cache.provideEntries requires { list, remove?, clear? }');
                    host('cache', 'provideEntries', { registered: true });
                    return keep(() => {});
                },
            }),
            net: null, // below
            media: Object.freeze({
                allow: (rule) => {
                    const registration = host('mediaRules', 'allow', {
                        hosts: Array.isArray(rule && rule.hosts) ? rule.hosts : [],
                        urls: Array.isArray(rule && rule.urls) ? rule.urls : [],
                        ttlMs: rule && typeof rule.ttlMs === 'number' ? rule.ttlMs : null,
                        followRedirects: Boolean(rule && rule.followRedirects),
                        resourceTypes: Array.isArray(rule && rule.resourceTypes) ? rule.resourceTypes : null,
                        hasTest: Boolean(rule && rule.test),
                    });
                    const off = keep(() => host('mediaRules', 'remove', { id: registration.id }));
                    // `off.add(url)` registers an address the source issued later, as the rule's own.
                    off.add = (url) => Boolean(host('mediaRules', 'addUrl', { id: registration.id, url: String(url) }));
                    return off;
                },
                parseRange: (header, size) => parseRange(header, size),
                serve: (name, handler) => {
                    if (typeof name !== 'string' || !MEDIA_NAME_PATTERN.test(name)) {
                        throw new Error('media.serve requires a name matching /^[a-z0-9][a-z0-9-]{0,63}$/');
                    }
                    if (typeof handler !== 'function') throw new TypeError('media.serve requires a handler function');
                    if (mediaHandlers.has(name)) throw new Error(`media.serve: "${name}" is already served`);
                    mediaHandlers.set(name, handler);
                    host('media', 'serveRegistered', { name });
                    return keep(() => {
                        mediaHandlers.delete(name);
                        try { host('media', 'serveReleased', { name }); } catch {}
                    });
                },
                url: (name, rest) => {
                    const encoded = encodeURIComponent(name);
                    const suffix = rest ? String(rest).replace(/^\/+/, '') : '';
                    return `folia-mod://${INFO.id}/_media/${encoded}${suffix ? '/' + suffix : ''}`;
                },
            }),
            shell: Object.freeze({
                openExternal: (url) => host('shell', 'openExternal', { url: String(url) }),
            }),
            dialog: Object.freeze({
                pickFile: async (options) => {
                    const result = host('dialog', 'pickFile', { options: options ?? {} });
                    return result && result.path ? result.path : null;
                },
            }),
            windows: Object.freeze({
                // Visible windows have no rune equivalent; opening throws rather than
                // pretending one exists. Hidden sandbox windows exist (below).
                // See docs/migration/MAIN-HOST-API-PORT.md.
                open: () => { throw new Error('windows-open-unavailable'); },
                // ytm's sandbox shape: a hidden, neutered page whose scripts the host
                // evaluates upstream-shape. The facade mirrors the Electron objects the
                // mod touches — loadURL/isDestroyed/destroy/once plus webContents'
                // executeJavaScript — with the neutering calls as no-ops because the
                // host window is hard-neutered by construction (blank origin served,
                // everything else 403, permissions denied, popups handled).
                hidden: (options) => {
                    const partition = options && typeof options.session === 'string' ? options.session : '';
                    const created = host('windows', 'createHidden', { partition });
                    const id = created && typeof created.id === 'number' ? created.id : 0;
                    if (!id) throw new Error('windows-hidden-unavailable');
                    let destroyed = false;
                    const closedListeners = new Set();
                    const markClosed = () => {
                        if (destroyed) return;
                        destroyed = true;
                        for (const listener of closedListeners) { try { listener(); } catch {} }
                        closedListeners.clear();
                    };
                    const window = {
                        loadURL: (url) => new Promise((resolve, reject) => {
                            try {
                                host('windows', 'navigateHidden', { id, url: String(url) });
                                resolve();
                            } catch (error) { reject(error); }
                        }),
                        isDestroyed: () => {
                            if (destroyed) return true;
                            try {
                                if (host('windows', 'hiddenIsDestroyed', { id })) { markClosed(); }
                            } catch { markClosed(); }
                            return destroyed;
                        },
                        destroy: () => {
                            if (destroyed) return;
                            try { host('windows', 'destroyHidden', { id }); } catch {}
                            markClosed();
                        },
                        once: (event, listener) => {
                            if (event === 'closed' && typeof listener === 'function') closedListeners.add(listener);
                        },
                        webContents: {
                            executeJavaScript: (code) => new Promise((resolve, reject) => {
                                try {
                                    const answer = host('windows', 'evaluateHidden', { id, code: String(code), timeoutMs: 15000 });
                                    const json = answer && typeof answer.resultJson === 'string' ? answer.resultJson : 'null';
                                    resolve(JSON.parse(json));
                                } catch (error) { reject(error); }
                            }),
                            // Neutering is host-side by construction; these exist so the
                            // sandbox's hardening calls are inert rather than missing.
                            setWindowOpenHandler: () => {},
                            setWebRTCIPHandlingPolicy: () => {},
                            on: () => {},
                        },
                    };
                    return window;
                },
                mainWindowPresent: () => Boolean(host('windows', 'mainWindowPresent', {})),
                onMainWindowChanged: (listener) => {
                    if (typeof listener !== 'function') throw new TypeError('windows.onMainWindowChanged requires a listener function');
                    hooks.mainWindow.add(listener);
                    return keep(() => hooks.mainWindow.delete(listener));
                },
            }),
            onBeforeUnload: (handler) => {
                if (typeof handler !== 'function') throw new TypeError('onBeforeUnload requires a handler function');
                hooks.beforeUnload.add(handler);
                return keep(() => hooks.beforeUnload.delete(handler));
            },
            onBeforeQuit: (handler) => {
                if (typeof handler !== 'function') throw new TypeError('onBeforeQuit requires a handler function');
                hooks.beforeQuit.add(handler);
                return keep(() => hooks.beforeQuit.delete(handler));
            },
            onPlayersOrphaned: (handler) => {
                if (typeof handler !== 'function') throw new TypeError('onPlayersOrphaned requires a handler function');
                hooks.playersOrphaned.add(handler);
                return keep(() => hooks.playersOrphaned.delete(handler));
            },
            diagnostics: Object.freeze({
                register: (sourceId, backend) => {
                    if (!INFO.sourceIds.includes(sourceId)) throw new Error(`diagnostics.register: "${String(sourceId)}" is not a source of this mod`);
                    if (!backend || typeof backend.getDiagnostics !== 'function') {
                        throw new TypeError('diagnostics.register requires a backend with getDiagnostics()');
                    }
                    return keep(() => {});
                },
                snapshot: async (sourceId) => {
                    if (!INFO.sourceIds.includes(sourceId)) throw new Error(`diagnostics.snapshot: "${String(sourceId)}" is not a source of this mod`);
                    return host('diagnostics', 'snapshot', { sourceId });
                },
                selfCheck: async (sourceId) => {
                    if (!INFO.sourceIds.includes(sourceId)) throw new Error(`diagnostics.selfCheck: "${String(sourceId)}" is not a source of this mod`);
                    return host('diagnostics', 'selfCheck', { sourceId });
                },
            }),
            native: Object.freeze({
                path: (name) => host('native', 'path', { name: String(name) }),
                load: (name) => { throw new Error(`native-load-unavailable:${String(name)}`); },
            }),
            reportError: (error, where) => {
                try { host('errors', 'report', { message: String(error && error.message || error), where: where ? String(where) : null }); } catch {}
            },
        };
        // api.net: fetch over the host transport, answering a web-shaped Response. Electron's
        // session.fetch resolves at response headers, so a streaming host answer stays a lazy
        // ReadableStream here; the whole-body base64 answer remains only as the compatibility
        // fallback for test/null hosts. Pulls poll the host without monopolizing the runtime —
        // media serving shares this same worker thread.
        const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
        const hostBodyStream = (streamId) => new ReadableStream({
            async pull(controller) {
                for (;;) {
                    let piece;
                    try {
                        piece = host('netFetch', 'read', { streamId });
                    } catch (error) {
                        controller.error(error instanceof Error ? error : new Error(String(error)));
                        return;
                    }
                    if (piece && piece.error) {
                        controller.error(new Error(String(piece.error)));
                        return;
                    }
                    if (piece && piece.done) {
                        controller.close();
                        return;
                    }
                    if (piece && typeof piece.chunkBase64 === 'string' && piece.chunkBase64.length) {
                        controller.enqueue(Buffer.from(piece.chunkBase64, 'base64')._bytes);
                        return;
                    }
                    if (!piece || piece.pending !== true) {
                        controller.error(new Error('net-stream-protocol-error'));
                        return;
                    }
                    await sleep(5);
                }
            },
            cancel() {
                try { host('netFetch', 'cancel', { streamId }); } catch {}
            },
        }, { highWaterMark: 4, size: (chunk) => chunk && chunk.byteLength || 0 });
        const netFetch = (url, init, sessionDirect) => new Promise((resolve, reject) => {
            init = init && typeof init === 'object' ? init : {};
            let result;
            try {
                result = host('netFetch', 'fetch', {
                    url: String(url),
                    method: init.method || 'GET',
                    headers: init.headers && typeof init.headers === 'object' ? init.headers : {},
                    body: typeof init.body === 'string' ? init.body : null,
                    timeoutMs: typeof init.timeoutMs === 'number' ? init.timeoutMs : null,
                    responseType: init.responseType === 'base64' ? 'base64' : null,
                    session: typeof init.session === 'string' ? init.session : null,
                    sessionDirect: sessionDirect === true,
                    stream: true,
                });
            } catch (error) {
                reject(error);
                return;
            }
            const body = result.streaming && typeof result.streamId === 'number'
                ? hostBodyStream(result.streamId)
                : Buffer.from(result.bodyBase64 || '', 'base64');
            const response = new Response(body, {
                status: result.status,
                statusText: result.statusText || '',
                headers: result.headers || {},
            });
            resolve(response);
        });
        members.net = Object.freeze({
            fetch: (url, init) => netFetch(url, init),
            request: (options) => {
                // Electron's ClientRequest for requests a web fetch cannot make: the node_shims transport
                // already provides the shape; the session goes through its partition option.
                const transport = __nodeBuiltin(String(options && options.url || '').startsWith('https') ? 'https' : 'http');
                return transport.request(options && options.url, options || {});
            },
            session: (name) => {
                // sourceApi.cjs sessionApi: the partition name is resolved host-side (own partitions
                // persist:folium.<mod>.<name>, claimed ones verbatim); the mod reads it back for
                // bookkeeping, upstream exposes it as a field.
                const partition = host('net', 'partitionOf', { name: String(name) });
                return {
                    partition,
                    fetch: (url, init) => netFetch(url, Object.assign({}, init || {}, { session: name }), true),
                    request: (options) => members.net.request(Object.assign({}, options || {}, { session: name })),
                    // Electron's session methods are promise-returning; the host transport is
                    // synchronous, so the promises resolve already-settled (exact upstream shape).
                    resolveProxy: (url) => Promise.resolve().then(() => host('net', 'sessionResolveProxy', { partition, url: String(url) })),
                    setProxy: (config) => Promise.resolve().then(() => host('net', 'sessionSetProxy', { partition, config: config && typeof config === 'object' ? config : {} })).then(() => undefined),
                    clearStorageData: (options) => Promise.resolve().then(() => host('net', 'sessionClearStorage', { partition, options: options && typeof options === 'object' ? options : {} })).then(() => undefined),
                    // Sandboxing a partition's windows needs the shell's network layer; the registration
                    // is real host-side bookkeeping, enforcement is the shell contract. The undo mirrors
                    // upstream's protocol.unhandle.
                    intercept: (scheme, handler) => {
                        if (scheme !== 'http' && scheme !== 'https') throw new Error('net.session().intercept takes "http" or "https"');
                        if (typeof handler !== 'function') throw new TypeError('net.session().intercept requires a function');
                        host('net', 'sessionIntercept', { partition, scheme });
                        return keep(() => {
                            try { host('net', 'sessionUnintercept', { partition, scheme }); } catch {}
                        });
                    },
                    // Upstream (sourceApi.cjs): every permission this partition's pages ask for or
                    // are checked for is refused; the undo clears both handlers, whoever set them.
                    refusePermissions: () => {
                        host('net', 'sessionRefusePermissions', { partition });
                        return keep(() => {
                            try { host('net', 'sessionUnrefusePermissions', { partition }); } catch {}
                        });
                    },
                };
            },
            resolveProxy: (url) => host('net', 'resolveProxy', { url: String(url) }),
        });
        return members;
    };

    /* ---------- activation (upstream nodeEntry.cjs startMain/load/unload) ---------- */
    let apiObject = null;
    globalThis.__mainSetup = (json) => {
        INFO = JSON.parse(json);
        INFO.permissions = INFO.permissions || [];
        INFO.legacyStoreKeys = INFO.legacyStoreKeys || [];
        INFO.sourceIds = INFO.sourceIds || [];
        apiObject = buildApi();
        return true;
    };

    const isThenable = (value) => value !== null && (typeof value === 'object' || typeof value === 'function') && typeof value.then === 'function';

    // Loads and activates the entry. `entrySource` is the compiled CJS text of mod.json's `main`.
    // Returns a promise resolving to the activation report, matching upstream's follow-don't-await shape:
    // activation state transitions are observable through __mainState().
    globalThis.__mainActivate = (entrySource) => {
        if (mainState !== 'none') return JSON.stringify({ ok: false, error: 'already-started' });
        let moduleFactory;
        try {
            const module = { exports: {} };
            const wrapper = new Function('exports', 'require', 'module', '__filename', '__dirname', entrySource + '\n//# sourceURL=folium-main-entry');
            wrapper(module.exports, requireFrom('/'), module, '/index.cjs', '/');
            moduleFactory = module.exports;
        } catch (error) {
            return JSON.stringify({ ok: false, error: `require failed: ${error && error.message || error}` });
        }
        if (typeof moduleFactory !== 'function') {
            return JSON.stringify({ ok: false, error: `mod main must export a function, got ${typeof moduleFactory}` });
        }
        let activation;
        try {
            activation = moduleFactory(apiObject);
        } catch (error) {
            return JSON.stringify({ ok: false, error: `activate failed: ${error && error.message || error}` });
        }
        const keepDisposer = (returned) => {
            // Folium 1.6 only: a `{ dispose }` object is read as its function.
            let activationValue = returned;
            if (INFO.manifest && INFO.manifest.folium === 1 && activationValue && typeof activationValue === 'object' && typeof activationValue.dispose === 'function') {
                activationValue = activationValue.dispose;
            }
            if (typeof activationValue !== 'function') return;
            if (unloaded) {
                runDisposer(activationValue);
                return;
            }
            disposers.push(activationValue);
        };
        if (isThenable(activation)) {
            mainState = 'activating';
            return activation.then(
                (returned) => {
                    keepDisposer(returned);
                    if (mainState === 'activating') mainState = 'ready';
                    return JSON.stringify({ ok: true, async: true });
                },
                (error) => {
                    if (mainState === 'activating') mainState = 'ready';
                    return JSON.stringify({ ok: false, error: `activate rejected: ${error && error.message || error}` });
                },
            );
        }
        keepDisposer(activation);
        mainState = 'ready';
        return JSON.stringify({ ok: true });
    };

    globalThis.__mainState = () => mainState;

    // Unload: disposers last-registered first, then the registries and release callbacks. One failing
    // never blocks the rest.
    globalThis.__mainUnload = () => {
        unloaded = true;
        const errors = [];
        while (disposers.length > 0) {
            const disposer = disposers.pop();
            try {
                disposer();
            } catch (error) {
                errors.push(String(error && error.message || error));
            }
        }
        rpcHandlers.clear();
        secretSubscriptions.clear();
        for (const off of releaseCallbacks.splice(0)) {
            try { off(); } catch {}
        }
        return JSON.stringify({ errors });
    };

    /* ---------- host-to-main dispatch entry points ---------- */
    // rpc.call from the client: run the handler, JSON in/out. Async handlers resolve through the pump.
    globalThis.__mainRpcCall = (name, argsJson) => {
        const handler = rpcHandlers.get(name);
        if (!handler) return Promise.resolve(JSON.stringify({ ok: false, error: 'rpc-not-found' }));
        let args;
        try {
            args = JSON.parse(argsJson);
        } catch {
            args = [];
        }
        try {
            return Promise.resolve(handler(...args)).then(
                (result) => JSON.stringify({ ok: true, result: result === undefined ? null : result }),
                (error) => JSON.stringify({ ok: false, error: String(error && error.message || error) }),
            );
        } catch (error) {
            return Promise.resolve(JSON.stringify({ ok: false, error: String(error && error.message || error) }));
        }
    };

    // media serve dispatch: the host protocol handler asks for one response. Streaming bodies stay
    // streaming across the JSON boundary: the metadata answer carries a stream id, and the bridge pulls
    // bounded chunks through __mainMediaPull exactly as Chromium pulls the web Response upstream.
    const mediaStreams = new Map();
    let nextMediaStreamId = 1;
    const MEDIA_STREAM_QUEUE_BYTES = 256 * 1024;
    const chunkBytes = (chunk) => {
        if (chunk === null || chunk === undefined) return new Uint8Array(0);
        if (chunk instanceof Buffer) return chunk._bytes;
        if (typeof chunk === 'string') return new Uint8Array(__utf8encode(chunk));
        if (chunk instanceof ArrayBuffer) return new Uint8Array(chunk);
        if (typeof ArrayBuffer !== 'undefined' && ArrayBuffer.isView && ArrayBuffer.isView(chunk)) {
            return new Uint8Array(chunk.buffer, chunk.byteOffset, chunk.byteLength);
        }
        if (Array.isArray(chunk)) return new Uint8Array(chunk);
        return new Uint8Array(0);
    };
    const wakeMediaSpace = (entry) => {
        const wake = entry.spaceWaiter;
        entry.spaceWaiter = null;
        if (wake) wake();
    };
    const registerMediaStream = (body) => {
        if (!body || typeof body.getReader !== 'function') return null;
        const id = nextMediaStreamId++;
        const entry = {
            reader: body.getReader(),
            chunks: [],
            bytes: 0,
            done: false,
            error: null,
            cancelled: false,
            spaceWaiter: null,
        };
        mediaStreams.set(id, entry);
        // Demand-pull the mod stream into a small bounded queue. The queue cap is the backpressure
        // upstream gets from the consumer; without it this JSON bridge would reintroduce whole-track
        // materialization one layer lower. Pull commands never wait inside the runtime: they read this
        // queue and answer pending, so one stalled track cannot head-of-line block another reader.
        (async () => {
            try {
                for (;;) {
                    if (entry.cancelled) break;
                    if (entry.bytes >= MEDIA_STREAM_QUEUE_BYTES) {
                        await new Promise((resolve) => { entry.spaceWaiter = resolve; });
                        continue;
                    }
                    const piece = await entry.reader.read();
                    if (entry.cancelled) break;
                    if (piece.done) {
                        entry.done = true;
                        break;
                    }
                    const bytes = chunkBytes(piece.value);
                    if (bytes.length) {
                        entry.chunks.push(bytes);
                        entry.bytes += bytes.length;
                    }
                }
            } catch (error) {
                entry.error = error instanceof Error ? error : new Error(String(error));
                entry.done = true;
            } finally {
                try { entry.reader.releaseLock(); } catch {}
                wakeMediaSpace(entry);
            }
        })();
        return id;
    };
    const takeMediaBytes = (entry, maxBytes) => {
        maxBytes = Math.max(1, Math.min(MEDIA_STREAM_QUEUE_BYTES, Number(maxBytes) || 65536));
        const amount = Math.min(maxBytes, entry.bytes);
        if (!amount) return new Uint8Array(0);
        const out = new Uint8Array(amount);
        let at = 0;
        while (at < amount && entry.chunks.length) {
            const chunk = entry.chunks[0];
            const take = Math.min(chunk.length, amount - at);
            out.set(chunk.subarray(0, take), at);
            at += take;
            if (take === chunk.length) entry.chunks.shift();
            else entry.chunks[0] = chunk.subarray(take);
        }
        entry.bytes -= at;
        if (entry.bytes < MEDIA_STREAM_QUEUE_BYTES) wakeMediaSpace(entry);
        return out;
    };

    globalThis.__mainMediaPull = (payloadJson) => {
        let payload;
        try {
            payload = JSON.parse(payloadJson);
        } catch {
            payload = {};
        }
        const id = Number(payload.streamId) || 0;
        const entry = mediaStreams.get(id);
        if (!entry) return Promise.resolve(JSON.stringify({ done: true, missing: true }));
        if (entry.bytes) {
            const bytes = takeMediaBytes(entry, payload.maxBytes);
            return Promise.resolve(JSON.stringify({ chunkBase64: Buffer.from(bytes).toString('base64'), done: false }));
        }
        if (entry.error) {
            mediaStreams.delete(id);
            return Promise.resolve(JSON.stringify({ done: true, error: String(entry.error && entry.error.message || entry.error) }));
        }
        if (entry.done) {
            mediaStreams.delete(id);
            return Promise.resolve(JSON.stringify({ done: true }));
        }
        return Promise.resolve(JSON.stringify({ pending: true }));
    };

    globalThis.__mainMediaCancel = (payloadJson) => {
        let payload;
        try {
            payload = JSON.parse(payloadJson);
        } catch {
            payload = {};
        }
        const id = Number(payload.streamId) || 0;
        const entry = mediaStreams.get(id);
        if (!entry) return Promise.resolve(JSON.stringify({ cancelled: true, missing: true }));
        entry.cancelled = true;
        wakeMediaSpace(entry);
        mediaStreams.delete(id);
        try {
            Promise.resolve(entry.reader.cancel()).catch(() => {});
        } catch {}
        return Promise.resolve(JSON.stringify({ cancelled: true }));
    };

    const drainStaticBody = (body) => {
        if (body === null || body === undefined) return Promise.resolve('');
        if (body instanceof Buffer) return Promise.resolve(body.toString('base64'));
        if (typeof body === 'string') return Promise.resolve(Buffer.from(body, 'utf8').toString('base64'));
        const bytes = __drainBody(body);
        return Promise.resolve(Buffer.from(bytes).toString('base64'));
    };

    globalThis.__mainMediaServe = (name, requestJson) => {
        const handler = mediaHandlers.get(name);
        if (!handler) return Promise.resolve(JSON.stringify({ found: false }));
        let request;
        try {
            request = JSON.parse(requestJson);
        } catch {
            request = {};
        }
        const failure = (error) => JSON.stringify({ found: true, failed: String(error && error.message || error) });
        try {
            return Promise.resolve(handler(request)).then((response) => {
                if (!response) return JSON.stringify({ found: true, empty: true });
                const headers = {};
                if (response.headers && typeof response.headers.forEach === 'function') {
                    response.headers.forEach((value, key) => { headers[key] = value; });
                }
                const body = response._body !== undefined ? response._body : null;
                let streamId = null;
                try {
                    streamId = registerMediaStream(body);
                } catch (error) {
                    return failure(error);
                }
                if (streamId !== null) {
                    return JSON.stringify({
                        found: true,
                        status: typeof response.status === 'number' ? response.status : 200,
                        headers,
                        streamed: true,
                        streamId,
                    });
                }
                return drainStaticBody(body).then(
                    (bodyBase64) => JSON.stringify({
                        found: true,
                        status: typeof response.status === 'number' ? response.status : 200,
                        headers,
                        bodyBase64,
                    }),
                    failure,
                );
            }, failure);
        } catch (error) {
            return Promise.resolve(JSON.stringify({ found: true, failed: String(error && error.message || error) }));
        }
    };

    // secrets change notice: keys only, listeners through the gate.
    globalThis.__mainSecretChanged = (key) => {
        const errors = [];
        for (const listener of Array.from(secretSubscriptions.values())) {
            try {
                listener(key);
            } catch (error) {
                errors.push(String(error && error.message || error));
            }
        }
        return JSON.stringify({ errors });
    };

    // onBeforeUnload / onBeforeQuit: upstream settles all handlers within 3s host-side; here the handlers
    // run and the engine bounds the wait. Resolves when all settle.
    const settleHooks = (set) => {
        const running = Array.from(set).map((handler) => {
            try {
                return Promise.resolve(handler()).catch(() => undefined);
            } catch {
                return Promise.resolve();
            }
        });
        return Promise.all(running).then(() => JSON.stringify({ settled: true }));
    };
    globalThis.__mainBeforeUnload = () => settleHooks(hooks.beforeUnload);
    globalThis.__mainBeforeQuit = () => settleHooks(hooks.beforeQuit);
    globalThis.__mainHasQuitHandlers = () => hooks.beforeQuit.size > 0;
    globalThis.__mainPlayersOrphaned = (reason) => {
        for (const handler of Array.from(hooks.playersOrphaned)) {
            try { handler(reason); } catch {}
        }
        return true;
    };
    globalThis.__mainWindowChanged = (present) => {
        for (const listener of Array.from(hooks.mainWindow)) {
            try { listener(present); } catch {}
        }
        return true;
    };
})();
