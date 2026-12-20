// Folium activation bridge. Runs inside QuickJS before the trusted mod module; it builds the
// capability-gated `folium` object and keeps executable handles inside this one isolate.
'use strict';

const S = {
    info: null,
    api: null,
    stopped: true,
    stopping: false,
    disposer: null,
    nextToken: 1,
    nextEventSequence: 1,
    registry: new Map(),
    sources: new Map(),
    events: new Map(),
    disposers: [],
    frames: new Map(),
    nextFrame: 1,
    pageStores: new Map(),
    activationDone: false,
    secretListeners: new Set(),
    rpcListeners: new Map(),
    pendingRpc: new Map(),
    nextRpc: 1,
};

const KNOWN_EVENTS = new Set([
    'playback.songChanged','playback.stateChanged','playback.seeked','lyrics.loaded','app.viewChanged','visualizer.modeChanged',
    'theme.changed','theme.overrideChanged','playback.likeChanged','playback.volumeChanged','playback.loopModeChanged',
    'playback.queueChanged','playback.failed','account.changed','equalizer.changed','visualizer.renderQualityChanged',
    'visualizer.tuningChanged','visualizer.beatEffectsChanged','visualizer.backgroundChanged','visualizer.animationIntensityChanged',
    'lyrics.transform','playback.beforePlay','omni.lyricsResolved','omni.audioSourceResolved'
]);
const EXPERIMENTAL_HOOKS = new Set(['omni.lyricsResolved', 'omni.audioSourceResolved']);
const STANDARD_SOURCE_CAPABILITIES = new Set([
    'search','songs','playback.audio','playback.external','playback.surface','reports','lyrics','auth','library','catalog',
    'recommendations','explore','mutations','covers','raw'
]);
const SOURCE_CAPABILITY_VERSIONS = Object.freeze({
    search:[1],songs:[1],'playback.audio':[1],'playback.external':[1],'playback.surface':[1],reports:[1],lyrics:[1],auth:[1],
    library:[1],catalog:[1],recommendations:[1],explore:[1],mutations:[1],covers:[1],raw:[1]
});

function isRecord(value) {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function deepFreeze(value, seen = new Set()) {
    if ((typeof value !== 'object' && typeof value !== 'function') || value === null || seen.has(value)) return value;
    seen.add(value);
    for (const key of Object.keys(value)) {
        const descriptor = Object.getOwnPropertyDescriptor(value, key);
        if (descriptor && Object.hasOwn(descriptor, 'value')) deepFreeze(descriptor.value, seen);
    }
    return Object.freeze(value);
}

function sanitize(value, seen = new WeakSet()) {
    if (value === undefined || typeof value === 'function' || typeof value === 'symbol' || typeof value === 'bigint') return undefined;
    if (value === null || typeof value === 'number' || typeof value === 'string' || typeof value === 'boolean') {
        return typeof value === 'number' && !Number.isFinite(value) ? null : value;
    }
    if (value instanceof Error) {
        return { name: value.name, message: value.message, ...(typeof value.code === 'string' ? { code: value.code } : {}) };
    }
    if (seen.has(value)) return null;
    seen.add(value);
    if (Array.isArray(value)) return value.map((item) => sanitize(item, seen) ?? null);
    if (typeof URL !== 'undefined' && value instanceof URL) return value.href;
    if (typeof Date !== 'undefined' && value instanceof Date) return value.toISOString();
    if (typeof value === 'object') {
        const out = {};
        for (const key of Object.keys(value)) {
            const item = sanitize(value[key], seen);
            if (item !== undefined) out[key] = item;
        }
        return out;
    }
    return undefined;
}

function jsonify(value) {
    return JSON.stringify(sanitize(value) ?? null);
}

function parseJson(text, fallback) {
    try { return JSON.parse(text); } catch { return fallback; }
}

function throwResult(text) {
    const result = parseJson(text, { error: { code: 'runtime-protocol', message: 'invalid host bridge response' } });
    if (result && result.error) {
        const error = new Error(result.error.message || result.error.code || 'host bridge error');
        if (result.error.code) error.code = result.error.code;
        throw error;
    }
    return result ? result.value : null;
}

function active(what) {
    if (S.stopped) throw new Error(`stopped: ${what}`);
}

function invoke(service, action, payload) {
    // Most upstream services remain callable on references held into teardown; writes that are
    // activation-scoped apply their own stopped rule before reaching the host.
    return throwResult(__foliumInvoke(service, action, jsonify(payload ?? {})));
}

function requireApiPermission(permission) {
    if (!S.info.permissions.includes(permission)) throw new Error(`permission-denied:${permission}`);
}

function stoppedWriteResult() {
    return deepFreeze({ ok: false, reason: 'stopped' });
}

function invokeWrite(service, action, payload) {
    // Upstream checks permission/context/arguments before the activation-stopped refusal. The arguments
    // live host-side here, so a dry-run invocation validates them without counting or applying the write.
    syncInvoke(service, action, Object.assign({}, payload, { _validateOnly: true }));
    if (S.stopped) return stoppedWriteResult();
    return syncInvoke(service, action, payload);
}

function syncInvoke(service, action, payload) {
    return invoke(service, action, payload);
}

function asyncInvoke(service, action, payload) {
    return Promise.resolve().then(() => invoke(service, action, payload));
}

function hasExperimental(name) {
    return S.info.experimental.includes(name);
}

function experimentalRefuse(name) {
    throw new Error(`experimental-not-declared:${name} (add it to "experimental" in mod.json)`);
}

function experimentalInert(id, extra) {
    return deepFreeze(Object.assign({ id: `${S.info.id}:${String(id)}`, unregister() {} }, extra || {}));
}

function registryHandle(kind, token, id, def) {
    const owner = { kind, token, id, def };
    return Object.freeze({
        id,
        unregister() {
            const kept = S.registry.get(token);
            if (kept !== owner) return;
            S.registry.delete(token);
            try { __foliumUnregister(kind, token); } catch {}
        },
        changed() {
            if (S.registry.get(token) !== owner) return;
            active(`${kind}.changed`);
        },
    });
}

function fallbackSettingValue(setting) {
    if (!isRecord(setting)) return undefined;
    if (setting.defaultValue !== undefined) return sanitize(setting.defaultValue);
    if (setting.type === 'number') return typeof setting.min === 'number' ? setting.min : 0;
    if (setting.type === 'boolean') return false;
    if (setting.type === 'select') return setting.options && setting.options[0] && typeof setting.options[0].value === 'string' ? setting.options[0].value : '';
    if (setting.type === 'color') return '#ffffff';
    return '';
}

function fallbackSettingsValues(schema) {
    const out = {};
    for (const setting of Array.isArray(schema) ? schema : []) {
        if (setting && typeof setting.key === 'string' && setting.type !== 'secret') out[setting.key] = fallbackSettingValue(setting);
    }
    return out;
}

function adoptSettingsValues(owner, schema, values) {
    const next = fallbackSettingsValues(schema);
    if (isRecord(values)) {
        for (const setting of Array.isArray(schema) ? schema : []) {
            if (setting && typeof setting.key === 'string' && setting.type !== 'secret' && Object.hasOwn(values, setting.key)) {
                next[setting.key] = sanitize(values[setting.key]);
            }
        }
    }
    owner.settingsValues = next;
    return deepFreeze({ ...owner.settingsValues });
}

function notifySettingsListeners(owner, values) {
    for (const listener of Array.from(owner.settingsListeners)) {
        try { listener(values); } catch (error) { __foliumLog('warn', `settings listener failed: ${error && error.message ? error.message : error}`); }
    }
}

const REGISTRY_PERMISSIONS = Object.freeze({ stageLayers: 'stageLayers' });
const UI_ONLY_REGISTRIES = new Set(['commands', 'stageLayers', 'playerPanelTabs', 'homeTabs', 'progressButtons', 'progressLayers', 'styles']);
const NO_SETTINGS = deepFreeze({
    schema: deepFreeze([]),
    get: () => deepFreeze({}),
    set() {},
    reset() {},
    onChange: () => () => {},
});
function inertRegistryHandle(id, settings) {
    const handle = { id: `${S.info.id}:${String(id)}`, unregister() {} };
    if (settings) handle.settings = NO_SETTINGS;
    return deepFreeze(handle);
}

function createRegistry(kind, context) {
    return Object.freeze({
        register(def) {
            const permission = REGISTRY_PERMISSIONS[kind];
            if (permission) requireApiPermission(permission);
            if (S.stopped || (UI_ONLY_REGISTRIES.has(kind) && context !== 'main')) {
                return inertRegistryHandle(def && def.id, kind === 'settingsSections');
            }
            const executable = {
                ...(kind === 'commands' ? { run: isRecord(def) && typeof def.run === 'function' } : {}),
                ...(kind === 'settingsSections' ? { settingsPanel: !isRecord(def) || def.settingsPanel === undefined ? undefined : typeof def.settingsPanel === 'function' } : {}),
                mount: isRecord(def) && typeof def.mount === 'function',
                settingsPanelPresent: isRecord(def) && def.settingsPanel !== undefined,
                settingsPanelFunction: isRecord(def) && typeof def.settingsPanel === 'function',
                settingsPanelTruthy: isRecord(def) && Boolean(def.settingsPanel),
                homeLabelValid: isRecord(def) && Boolean(def.label) && typeof def.label === 'object' && !Array.isArray(def.label)
                    && Object.values(def.label).every((value) => value === undefined || typeof value === 'string'),
                homeOrderInvalid: isRecord(def) && def.order !== undefined && !Number.isFinite(def.order),
                progressHideNonBoolean: isRecord(def) && def.hideWhenCollapsed !== undefined && typeof def.hideWhenCollapsed !== 'boolean',
            };
            const token = `${S.info.instance}.${S.nextToken++}`;
            const response = parseJson(__foliumRegister(kind, token, jsonify(def), JSON.stringify(executable)), null);
            if (!response) throw new Error('runtime-protocol: empty registry response');
            if (response.error) {
                const error = new Error(response.error.message || response.error.code);
                error.code = response.error.code;
                throw error;
            }
            const owner = { kind, token, id: response.id, def };
            S.registry.set(token, owner);
            let handle = registryHandle(kind, token, response.id, def);
            if (kind === 'commands') owner.run = def.run;
            if (kind === 'settingsSections') {
                const schema = isRecord(response.definition) && Array.isArray(response.definition.settings) ? response.definition.settings : (Array.isArray(def.settings) ? def.settings : []);
                const secretKeys = schema.filter((setting) => isRecord(setting) && setting.type === 'secret' && typeof setting.key === 'string').map((setting) => setting.key);
                if (secretKeys.length > 0 && context === 'main') syncInvoke('folium.secrets', 'declare', { keys: secretKeys });
                owner.settingsSchema = schema;
                owner.settingsScope = `settings:${response.id}`;
                owner.settingsListeners = new Set();
                owner.settingsValues = fallbackSettingsValues(schema);
                const readValues = () => deepFreeze({ ...owner.settingsValues });
                const readHostValues = () => {
                    try {
                        const stored = syncInvoke('folium.params', 'get', { scope: owner.settingsScope, schema });
                        return adoptSettingsValues(owner, schema, stored);
                    } catch {
                        return readValues();
                    }
                };
                const publish = (values) => {
                    notifySettingsListeners(owner, values);
                    return values;
                };
                readHostValues();
                const settings = Object.freeze({
                    schema: deepFreeze(schema.map((setting) => sanitize(setting))),
                    get: () => readHostValues(),
                    set(patch) {
                        if (!isRecord(patch)) throw new TypeError('settings.set requires an object');
                        try {
                            const stored = syncInvoke('folium.params', 'set', { scope: owner.settingsScope, schema, patch: sanitize(patch) ?? {} });
                            return publish(adoptSettingsValues(owner, schema, stored));
                        } catch {
                            const next = { ...owner.settingsValues };
                            for (const key of Object.keys(patch)) {
                                if (Object.hasOwn(next, key)) next[key] = sanitize(patch[key]);
                            }
                            return publish(adoptSettingsValues(owner, schema, next));
                        }
                    },
                    reset() {
                        try {
                            const stored = syncInvoke('folium.params', 'reset', { scope: owner.settingsScope, schema });
                            return publish(adoptSettingsValues(owner, schema, stored));
                        } catch {
                            return publish(adoptSettingsValues(owner, schema, fallbackSettingsValues(schema)));
                        }
                    },
                    onChange(listener) {
                        if (typeof listener !== 'function') throw new TypeError('settings.onChange requires a function');
                        owner.settingsListeners.add(listener);
                        return () => { owner.settingsListeners.delete(listener); };
                    },
                });
                handle = Object.freeze({ ...handle, settings });
            }
            return handle;
        },
    });
}

function createRegistries(context) {
    const out = {};
    for (const kind of ['visualizers','tunings','commands','backgrounds','stageLayers','settingsSections','playerPanelTabs','homeTabs','progressButtons','progressLayers','styles']) {
        out[kind] = createRegistry(kind, context);
    }
    return deepFreeze(out);
}

function sourceMembers(object) {
    if (!isRecord(object)) return [];
    return Object.keys(object).filter((key) => object[key] !== undefined && object[key] !== null);
}

function sourceCapabilityMap(def) {
    if (!isRecord(def.capabilities)) throw new TypeError('sources.register: capabilities must be an object');
    const capabilities = {};
    for (const key of Object.keys(def.capabilities)) {
        capabilities[key] = sourceMembers(def.capabilities[key]);
    }
    return capabilities;
}

// The executable members cannot cross the isolate boundary, but the access flags upstream derives
// sourceDeclarations from are data. Keep just those beside the member map.
function sourceDeclarationMeta(def) {
    const capabilities = {};
    if (isRecord(def.capabilities)) {
        for (const key of Object.keys(def.capabilities)) {
            const capability = def.capabilities[key];
            if (!isRecord(capability)) continue;
            const item = {};
            if (typeof capability.access === 'string') item.access = capability.access;
            if (typeof capability.metadataMatch === 'boolean') item.metadataMatch = capability.metadataMatch;
            if (capability.crossSource) {
                item.crossSource = { linesOnly: isRecord(capability.crossSource) && capability.crossSource.linesOnly === true };
            }
            if (key === 'raw@1') {
                // raw@1's backend table facts are data, not callable members; platform.raw's host-side
                // validation needs them after the executable object itself has stayed inside the isolate.
                if (isRecord(capability.backend)) {
                    item.backend = {
                        name: typeof capability.backend.name === 'string' ? capability.backend.name : '',
                        version: typeof capability.backend.version === 'string' ? capability.backend.version : '',
                    };
                }
                if (Array.isArray(capability.reservedParams)) item.reservedParams = capability.reservedParams.filter((name) => typeof name === 'string');
                if (Array.isArray(capability.credentialFields)) item.credentialFields = capability.credentialFields.filter((name) => typeof name === 'string');
            }
            capabilities[key] = item;
        }
    }
    return { checksAvailability: typeof def.getAvailability === 'function', capabilities };
}

const SOURCE_ERROR_CODES = Object.freeze([
    'auth-required', 'unsupported', 'not-public', 'unavailable', 'not-playable', 'preview-only',
    'subscription-required', 'region-restricted', 'network', 'invalid-response',
]);
function sourceError(code, message, details) {
    if (!SOURCE_ERROR_CODES.includes(code)) {
        throw new TypeError(`sources.error: code must be one of ${SOURCE_ERROR_CODES.join(', ')}`);
    }
    const extra = isRecord(details) ? details : {};
    const error = new Error(typeof message === 'string' ? message : 'source error');
    error.name = 'OnlineProviderError';
    error.code = code;
    if (Object.hasOwn(extra, 'cause')) error.cause = extra.cause;
    if (typeof extra.httpStatus === 'number' && Number.isInteger(extra.httpStatus)) error.httpStatus = extra.httpStatus;
    if (typeof extra.retryAfterMs === 'number' && Number.isFinite(extra.retryAfterMs) && extra.retryAfterMs >= 0) error.retryAfterMs = extra.retryAfterMs;
    return error;
}

function supportsSourceCapability(id, version) {
    return typeof id === 'string' && STANDARD_SOURCE_CAPABILITIES.has(id)
        && Array.isArray(SOURCE_CAPABILITY_VERSIONS[id]) && SOURCE_CAPABILITY_VERSIONS[id].includes(version);
}

function sourceHostId(sourceId, what = 'sources.pageStore') {
    const source = S.info.sources.find((candidate) => candidate.id === sourceId || candidate.hostId === sourceId);
    if (!source) throw new Error(`${what}: "${sourceId}" is not a source of this mod's mod.json`);
    return source.hostId;
}


function makeHostUrl(href) {
    if (typeof URL !== 'undefined') {
        try { return new URL(href); } catch {}
    }
    const match = /^(https?):\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#[^]*)?$/.exec(String(href));
    if (!match) return null;
    const protocol = `${match[1]}:`;
    const host = match[2];
    const hostname = host.split(':')[0];
    const pathname = match[3] || '/';
    const search = match[4] || '';
    return {
        href: String(href), protocol, host, hostname, pathname, search,
        origin: `${protocol}//${host}`,
        searchParams: {
            get(name) {
                for (const part of search.replace(/^\?/, '').split('&')) {
                    const at = part.indexOf('=');
                    const key = decodeURIComponent((at >= 0 ? part.slice(0, at) : part).replace(/\+/g, ' '));
                    if (key === name) return decodeURIComponent((at >= 0 ? part.slice(at + 1) : '').replace(/\+/g, ' '));
                }
                return null;
            },
        },
        toString() { return String(href); },
    };
}

function reviveHostValues(value) {
    if (Array.isArray(value)) return value.map(reviveHostValues);
    if (isRecord(value)) {
        if (typeof value.__foliumUrl === 'string') return makeHostUrl(value.__foliumUrl);
        const out = {};
        for (const key of Object.keys(value)) out[key] = reviveHostValues(value[key]);
        return out;
    }
    return value;
}

function createPageStore(hostId) {
    if (S.pageStores.has(hostId)) return S.pageStores.get(hostId);
    const memory = new Map();
    let hostBacked = true;
    try { syncInvoke('pageStore', 'create', { sourceId: hostId }); } catch { hostBacked = false; }
    const keyOf = (key) => {
        if (typeof key !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/.test(key)) {
            throw new TypeError('pageStore: a key is 1 to 128 letters, digits, _, . and -');
        }
        return key;
    };
    const call = (action, payload, fallback) => {
        if (!hostBacked) return fallback();
        try { return syncInvoke('pageStore', action, Object.assign({ sourceId: hostId }, payload)); }
        catch { hostBacked = false; return fallback(); }
    };
    const api = Object.freeze({
        get(key) {
            const checked = keyOf(key);
            return call('get', { key: checked }, () => memory.get(checked) ?? null) ?? null;
        },
        set(key, value) {
            if (value !== null && typeof value !== 'string') throw new TypeError('pageStore.set: a value is a string, or null to remove it');
            const checked = keyOf(key);
            call('set', { key: checked, value }, () => {
                if (value === null) memory.delete(checked);
                else memory.set(checked, value);
                return null;
            });
        },
        keys() {
            return call('keys', {}, () => Array.from(memory.keys())) ?? [];
        },
    });
    S.pageStores.set(hostId, api);
    return api;
}

function isFoliumText(value) {
    if (typeof value === 'string') return true;
    if (!isRecord(value)) return false;
    if (typeof value.i18nKey === 'string') return true;
    return Object.values(value).some((entry) => typeof entry === 'string');
}

function inertSourceHandle(id) {
    return Object.freeze({ id, unregister() {}, changed() {}, notify() {} });
}

function createSourcesService(isSourceMod, context) {
    const refuse = (what) => {
        if (!isSourceMod) throw new Error(`not-a-source-mod: ${what} is for a mod that declares "sources" in mod.json`);
        throw new Error(`sources-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        register(def) {
            if (!isSourceMod || context !== 'main') refuse('sources.register');
            if (!isRecord(def)) throw new TypeError('sources.register requires a source definition');
            if (typeof def.id !== 'string' || !def.id) throw new TypeError('sources.register: id must be the id of a source in mod.json');
            if (!isFoliumText(def.displayName)) throw new TypeError('sources.register: displayName must be a FoliumText');
            if (def.shortName !== undefined && !isFoliumText(def.shortName)) throw new TypeError('sources.register: shortName must be a FoliumText');
            if (!isRecord(def.capabilities)) throw new TypeError('sources.register: capabilities must be an object');
            const hostId = sourceHostId(def.id, 'sources.register');
            if (S.stopped) return inertSourceHandle(hostId);
            const capabilities = sourceCapabilityMap(def);
            const token = `${S.info.instance}.${S.nextToken++}`;
            const response = parseJson(__foliumRegisterSource(token, jsonify({ ...sanitize(def), capabilities, declarationMeta: sourceDeclarationMeta(def) })), null);
            if (!response) throw new Error('runtime-protocol: empty source registry response');
            if (response.error) {
                const error = new Error(response.error.message || response.error.code);
                error.code = response.error.code;
                throw error;
            }
            const inert = Boolean(response.inert);
            S.sources.set(token, { token, id: response.id, localId: def.id, def, inert });
            const owner = S.sources.get(token) || { token };
            return Object.freeze({
                id: response.id,
                unregister() {
                    if (inert || S.sources.get(token) !== owner) return;
                    S.sources.delete(token);
                    try { __foliumUnregisterSource(token); } catch {}
                },
                changed() {
                    if (inert || S.sources.get(token) !== owner) return;
                    try {
                        const changedCapabilities = sourceCapabilityMap(def);
                        __foliumChangeSource(token, jsonify({ ...sanitize(def), capabilities: changedCapabilities, declarationMeta: sourceDeclarationMeta(def) }));
                    } catch (error) {
                        __foliumLog('warn', `source ${response.id} changed: ${error && error.message ? error.message : error}`);
                    }
                },
                notify() {
                    if (inert || S.sources.get(token) !== owner) return;
                },
            });
        },
        supports: supportsSourceCapability,
        error: sourceError,
        pageStore(sourceId) {
            if (!isSourceMod || context !== 'main') refuse('sources.pageStore');
            return createPageStore(sourceHostId(sourceId));
        },
    });
}

function createI18nService(folium2) {
    if (!folium2) return undefined;
    const keyPattern = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$/;
    const paramsOf = (params, member) => {
        if (params === undefined) return undefined;
        if (!isRecord(params)) throw new TypeError(`i18n.${member}: params must be an object of strings and numbers`);
        const clean = {};
        for (const [key, value] of Object.entries(params)) {
            if (typeof value === 'string' || typeof value === 'number') clean[key] = value;
        }
        return deepFreeze(clean);
    };
    return deepFreeze({
        key(key, params) {
            if (typeof key !== 'string' || !keyPattern.test(key)) throw new TypeError('i18n.key requires a key of letters, digits, _, . and -');
            const clean = paramsOf(params, 'key');
            return deepFreeze({ i18nKey: key, ...(clean ? { params: clean } : {}) });
        },
        text(key, params) {
            if (typeof key !== 'string' || !keyPattern.test(key)) throw new TypeError('i18n.text requires a key of letters, digits, _, . and -');
            return invoke('i18n', 'text', { key, params: sanitize(paramsOf(params, 'text')) });
        },
    });
}

const EVENT_PRIORITY_RANK = Object.freeze({ highest: 0, high: 1, normal: 2, low: 3, lowest: 4 });
function sortedEventListeners(listeners) {
    return [...listeners].sort((left, right) => left.rank - right.rank || left.sequence - right.sequence);
}
function createEventsService() {
    return deepFreeze({
        on(name, handler, options) {
            if (typeof name !== 'string' || !KNOWN_EVENTS.has(name)) throw new Error(`unknown-event:${String(name)}`);
            if (EXPERIMENTAL_HOOKS.has(name) && !hasExperimental('omni.hooks')) {
                throw new Error(`experimental-not-declared:omni.hooks (add it to "experimental" in mod.json)`);
            }
            if (S.stopped) return () => {};
            if (typeof handler !== 'function') throw new Error(`events.on(${name}): handler must be a function`);
            const priority = isRecord(options) && options.priority !== undefined ? options.priority : 'normal';
            const rank = EVENT_PRIORITY_RANK[priority];
            if (rank === undefined) throw new Error(`events.on(${name}): unknown priority "${String(priority)}"`);
            let listeners = S.events.get(name);
            if (!listeners) {
                listeners = [];
                S.events.set(name, listeners);
            }
            const token = `${S.info.instance}.${S.nextToken++}`;
            listeners.push({ token, handler, rank, sequence: S.nextEventSequence++ });
            try { __foliumEvent('subscribe', name, token, priority); } catch {}
            let subscribed = true;
            return () => {
                if (!subscribed) return;
                subscribed = false;
                const current = S.events.get(name);
                if (current) {
                    const index = current.findIndex((entry) => entry.token === token);
                    if (index >= 0) current.splice(index, 1);
                    if (current.length === 0) S.events.delete(name);
                }
                try { __foliumEvent('unsubscribe', name, token, priority); } catch {}
            };
        },
    });
}

function cloneSong(song) {
    return isRecord(song) ? JSON.parse(JSON.stringify(sanitize(song) || {})) : song;
}

function requireSongRef(song) {
    if (!song || typeof song.ref !== 'string') throw new Error('song-ref-required: pass a song DTO that came from the host');
    return song.ref;
}

function finitePlaybackNumber(method, value) {
    if (!Number.isFinite(value)) throw new Error(`${method} requires a finite number`);
    return value;
}

function queuePageOptions(options) {
    const source = isRecord(options) ? options : {};
    if (source.offset !== undefined && !Number.isFinite(source.offset)) throw new Error('playback.getQueue: offset must be a finite number');
    if (source.limit !== undefined && !Number.isFinite(source.limit)) throw new Error('playback.getQueue: limit must be a finite number');
    const limit = source.limit === undefined ? 500 : Math.floor(source.limit);
    return {
        ...(source.offset === undefined ? {} : { offset: Math.floor(source.offset) }),
        limit: Math.max(1, Math.min(500, limit)),
    };
}

function createPlaybackService(context) {
    const actions = () => {
        if (context !== 'main') throw new Error(`playback-unavailable-in-${context}-context`);
    };
    const control = () => {
        requireApiPermission('playback.control');
        actions();
    };
    return deepFreeze({
        getState() { actions(); return syncInvoke('playback', 'getState', {}); },
        play() { control(); syncInvoke('playback', 'play', {}); },
        pause() { control(); syncInvoke('playback', 'pause', {}); },
        toggle() { control(); syncInvoke('playback', 'toggle', {}); },
        seek(seconds) {
            if (!Number.isFinite(seconds)) throw new Error('playback.seek requires a finite number of seconds');
            control();
            syncInvoke('playback', 'seek', { seconds: Math.max(0, seconds) });
        },
        seekToLyricTime(lyricSeconds) {
            if (!Number.isFinite(lyricSeconds)) throw new Error('playback.seekToLyricTime requires a finite number of seconds');
            control();
            syncInvoke('playback', 'seekToLyricTime', { lyricSeconds });
        },
        next() { control(); syncInvoke('playback', 'next', {}); },
        previous() { control(); syncInvoke('playback', 'previous', {}); },
        async playSong(song) { control(); return invoke('playback', 'playSongRef', { ref: requireSongRef(song) }); },
        enqueue(song) { control(); return syncInvoke('playback', 'enqueueSongRef', { ref: requireSongRef(song) }); },
        shuffleQueue() { control(); return syncInvoke('playback', 'shuffleQueue', {}); },
        toggleLike() { control(); return syncInvoke('playback', 'toggleLike', {}); },
        getVolume() { actions(); return syncInvoke('playback', 'getVolume', {}); },
        setVolume(volume) {
            if (!Number.isFinite(volume)) throw new Error('playback.setVolume requires a finite number');
            control();
            syncInvoke('playback', 'setVolume', { volume: Math.min(1, Math.max(0, volume)) });
        },
        setMuted(muted) {
            if (typeof muted !== 'boolean') throw new Error('playback.setMuted requires a boolean');
            control();
            syncInvoke('playback', 'setMuted', { muted });
        },
        getLoopMode() { actions(); return syncInvoke('playback', 'getLoopMode', {}); },
        setLoopMode(mode) {
            if (!['off', 'all', 'one'].includes(mode)) throw new Error(`playback.setLoopMode: unknown mode "${String(mode)}"`);
            control();
            syncInvoke('playback', 'setLoopMode', { mode });
        },
        getQueue(options) {
            const page = queuePageOptions(options);
            actions();
            return syncInvoke('playback', 'getQueue', page);
        },
        async playQueueItem(index, expectedRef) {
            if (!Number.isInteger(index)) throw new Error('playback.playQueueItem requires an integer index');
            control();
            return invoke('playback', 'playQueueItem', { index, expectedRef });
        },
        async replaceQueue(songs, options) {
            requireApiPermission('playback.queue');
            actions();
            if (!Array.isArray(songs)) throw new TypeError('invalid-arguments: songs must be an array');
            if (songs.length > 5000) throw new TypeError('invalid-arguments: songs holds more than 5000 songs');
            const refs = [];
            for (let index = 0; index < songs.length; index += 1) {
                const ref = isRecord(songs[index]) ? songs[index].ref : undefined;
                if (typeof ref !== 'string' || !ref.startsWith('song-')) {
                    throw new TypeError(`invalid-arguments: songs[${index}] is not a song DTO that came from the host`);
                }
                refs.push(ref);
            }
            const expectedVersion = isRecord(options) ? options.expectedVersion : undefined;
            if (typeof expectedVersion !== 'string' || expectedVersion === '') throw new TypeError('invalid-arguments: expectedVersion must be a string');
            return syncInvoke('playback', 'replaceQueue', { refs, expectedVersion });
        },
    });
}

function createUiService(context) {
    const main = () => {
        if (context !== 'main') throw new Error(`ui-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        async icon(name, options) { return invoke('ui', 'icon', { name, options: sanitize(options) ?? {} }); },
        embed() { main(); throw new Error('host-service-unavailable:ui.embed'); },
        toast(message, options) {
            main();
            return syncInvoke('ui', 'toast', { message: String(message), options: sanitize(options) ?? {} });
        },
        openPlayerPanel(tab) {
            main();
            return syncInvoke('ui', 'openPlayerPanel', { tab: tab ? `folium:${S.info.id}:${tab}` : null });
        },
        openHomeTab(tabId) {
            const id = `${S.info.id}:${String(tabId)}`;
            const registered = Array.from(S.registry.values()).some((owner) => owner.kind === 'homeTabs' && owner.id === id);
            if (!registered) throw new Error(`home-tab-not-registered:${String(tabId)}`);
            main();
            return syncInvoke('ui', 'openHomeTab', { tabId });
        },
        navigate(view) {
            if (view !== 'home' && view !== 'player') throw new Error(`ui.navigate: unknown view "${String(view)}"`);
            main();
            return syncInvoke('ui', 'navigate', { view });
        },
        openVolume() { main(); return syncInvoke('ui', 'openVolume', {}); },
        back() { main(); return syncInvoke('ui', 'back', {}); },
    });
}

function decodeBase64(text) {
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    let out = '';
    let bits = 0;
    let bitCount = 0;
    for (const ch of String(text || '')) {
        if (ch === '=' || ch.charCodeAt(0) === 10 || ch.charCodeAt(0) === 13) continue;
        const value = alphabet.indexOf(ch);
        if (value < 0) continue;
        bits = (bits << 6) | value;
        bitCount += 6;
        if (bitCount >= 8) {
            bitCount -= 8;
            out += String.fromCharCode((bits >> bitCount) & 255);
        }
    }
    return out;
}

function binaryStringToArrayBuffer(text) {
    const out = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i) & 255;
    return out.buffer;
}

function utf8DecodeBinaryString(text) {
    let out = '';
    for (let i = 0; i < text.length;) {
        const first = text.charCodeAt(i++);
        if (first < 0x80) {
            out += String.fromCharCode(first);
        } else if (first < 0xe0) {
            const second = text.charCodeAt(i++) & 63;
            out += String.fromCharCode(((first & 31) << 6) | second);
        } else if (first < 0xf0) {
            const second = text.charCodeAt(i++) & 63;
            const third = text.charCodeAt(i++) & 63;
            out += String.fromCharCode(((first & 15) << 12) | (second << 6) | third);
        } else {
            const second = text.charCodeAt(i++) & 63;
            const third = text.charCodeAt(i++) & 63;
            const fourth = text.charCodeAt(i++) & 63;
            let point = ((first & 7) << 18) | (second << 12) | (third << 6) | fourth;
            point -= 0x10000;
            out += String.fromCharCode(0xd800 + (point >> 10), 0xdc00 + (point & 1023));
        }
    }
    return out;
}

function buildNetResponse(raw, bytes) {
    const headers = deepFreeze(Object.assign({}, isRecord(raw.headers) ? raw.headers : {}));
    let text = typeof raw.bodyBase64 === 'string' ? null : (typeof raw.body === 'string' ? raw.body : '');
    const binary = typeof raw.bodyBase64 === 'string' ? decodeBase64(raw.bodyBase64) : null;
    const textOf = () => {
        if (text === null) text = utf8DecodeBinaryString(binary || '');
        return text;
    };
    const arrayBuffer = () => (binary === null
        ? binaryStringToArrayBuffer(typeof raw.body === 'string' ? raw.body : '')
        : binaryStringToArrayBuffer(binary));
    return deepFreeze({
        ok: Number(raw.status || 0) >= 200 && Number(raw.status || 0) < 300,
        status: Number(raw.status || 0),
        statusText: String(raw.statusText || ''),
        headers,
        text: textOf,
        json() { return JSON.parse(textOf()); },
        ...(bytes ? { arrayBuffer } : {}),
    });
}

function createNetService(isSourceMod, context) {
    return deepFreeze({
        async fetch(url, init = {}) {
            if (context !== 'main') throw new Error(`net-unavailable-in-${context}-context`);
            const sent = Object.assign({}, sanitize(init) || {});
            const responseType = sent.responseType;
            const session = sent.session;
            delete sent.responseType;
            delete sent.session;
            if (isSourceMod) {
                if (responseType === 'arrayBuffer') sent.responseType = 'base64';
                if (typeof session === 'string') sent.session = session;
            }
            const response = await asyncInvoke('net', 'fetch', Object.assign({ url: String(url) }, sent));
            return buildNetResponse(response, isSourceMod);
        },
    });
}

function simpleAsyncService(service, actions, payloadMappers = {}) {
    const out = {};
    for (const action of actions) {
        out[action] = async (...args) => invoke(service, action, (payloadMappers[action] || ((values) => ({ args: values })))(args));
    }
    return out;
}

function createStorageService(context) {
    if (context !== 'main') {
        const unavailable = () => Promise.reject(new Error(`storage-unavailable-in-${context}-context`));
        return deepFreeze({ get: unavailable, set: unavailable, has: unavailable, delete: unavailable, keys: unavailable });
    }
    return deepFreeze({
        async get(key) {
            const value = await invoke('storage', 'get', { key });
            return value ?? undefined;
        },
        async set(key, value) { return invoke('storage', 'set', { key, value: sanitize(value) }); },
        async has(key) { return invoke('storage', 'has', { key }); },
        async delete(key) { return invoke('storage', 'delete', { key }); },
        async keys() { return invoke('storage', 'keys', {}); },
    });
}

function notifySecretListeners(key) {
    for (const listener of Array.from(S.secretListeners)) {
        try { listener(String(key)); } catch (error) { __foliumLog('warn', `secret change listener failed: ${error && error.message ? error.message : error}`); }
    }
}

function createSecretsService(context) {
    if (context !== 'main') {
        const unavailable = () => Promise.reject(new Error(`secrets-unavailable-in-${context}-context`));
        return deepFreeze({ get: unavailable, has: unavailable, set: unavailable, subscribe: () => () => {} });
    }
    return deepFreeze({
        async get(key) { return invoke('secrets', 'get', { key }); },
        async has(key) { return invoke('secrets', 'has', { key }); },
        async set(key, value) {
            const result = await invoke('secrets', 'set', { key, value });
            notifySecretListeners(key);
            return result;
        },
        subscribe(listener) {
            if (typeof listener !== 'function') throw new TypeError('secrets.subscribe requires a function');
            active('secrets.subscribe');
            S.secretListeners.add(listener);
            return () => { S.secretListeners.delete(listener); };
        },
    });
}

const WORD_COLOR_CJK_REGEX = /[\u4e00-\u9fa5\u3040-\u30ff\uac00-\ud7af]/;
const isWordColorCjk = (text) => WORD_COLOR_CJK_REGEX.test(text);
const normalizeWordColorToken = (text) => text.toLowerCase().replace(/[^\w]/g, '');
const resolveWordColorEntryText = (entry) => {
    if (!entry || typeof entry !== 'object' || !('word' in entry)) return '';
    return typeof entry.word === 'string' ? entry.word.trim() : '';
};
const resolveWordColorEntryColor = (entry) => {
    if (!entry || typeof entry !== 'object' || !('color' in entry)) return '';
    return typeof entry.color === 'string' ? entry.color : '';
};
const wordColorRangesOverlap = (a, b) => a.startOffset < b.endOffset && b.startOffset < a.endOffset;
const selectNonOverlappingWordColorRanges = (ranges) => {
    const selected = [];
    const prioritySorted = [...ranges].sort((a, b) => (
        b.priority - a.priority || a.startOffset - b.startOffset || a.endOffset - b.endOffset
    ));
    prioritySorted.forEach((range) => {
        if (!selected.some((current) => wordColorRangesOverlap(current, range))) selected.push(range);
    });
    return selected.sort((a, b) => a.startOffset - b.startOffset || a.endOffset - b.endOffset);
};
const prepareWordColorMatchers = (wordColors, keywordColoringEnabled = true) => {
    if (!keywordColoringEnabled || !wordColors || wordColors.length === 0) return [];
    return wordColors.flatMap((entry) => {
        const target = resolveWordColorEntryText(entry);
        if (!target) return [];
        const color = resolveWordColorEntryColor(entry);
        if (!color) return [];
        if (isWordColorCjk(target)) {
            return [{ color, cjkPhrases: [target], englishWords: [], priority: target.length }];
        }
        const englishWords = target.split(/\s+/).map(normalizeWordColorToken).filter(Boolean);
        if (englishWords.length === 0) return [];
        return [{ color, cjkPhrases: [], englishWords, priority: Math.max(...englishWords.map((word) => word.length)) }];
    });
};
const buildWordColorRangesFromMatchers = (lineText, matchers) => {
    if (!lineText || matchers.length === 0) return [];
    const ranges = [];
    const englishColorByWord = new Map();
    matchers.forEach((matcher) => {
        matcher.cjkPhrases.forEach((target) => {
            let cursor = 0;
            while (cursor < lineText.length) {
                const startOffset = lineText.indexOf(target, cursor);
                if (startOffset < 0) break;
                ranges.push({ startOffset, endOffset: startOffset + target.length, color: matcher.color, priority: matcher.priority });
                cursor = startOffset + Math.max(target.length, 1);
            }
        });
        matcher.englishWords.forEach((word) => {
            const current = englishColorByWord.get(word);
            if (!current || matcher.priority > current.priority) englishColorByWord.set(word, { color: matcher.color, priority: matcher.priority });
        });
    });
    if (englishColorByWord.size > 0) {
        const wordRegex = /\w+/g;
        let match;
        while ((match = wordRegex.exec(lineText)) !== null) {
            const wordColor = englishColorByWord.get(normalizeWordColorToken(match[0]));
            if (wordColor) ranges.push({ startOffset: match.index, endOffset: match.index + match[0].length, color: wordColor.color, priority: wordColor.priority });
        }
    }
    return selectNonOverlappingWordColorRanges(ranges);
};
function buildWordColorRanges(lineText, wordColors, keywordColoringEnabled = true) {
    return buildWordColorRangesFromMatchers(lineText, prepareWordColorMatchers(wordColors, keywordColoringEnabled));
}
function resolveWordColor(wordText, wordColors, fallbackColor, options) {
    const keywordColoringEnabled = options?.keywordColoringEnabled !== false;
    const cjkMatchMode = options?.cjkMatchMode || 'target-contains-token';
    if (!keywordColoringEnabled || !wordColors || wordColors.length === 0) return fallbackColor;
    const cleanCurrent = String(wordText ?? '').trim();
    if (!cleanCurrent) return fallbackColor;
    const matched = wordColors.find((entry) => {
        const target = resolveWordColorEntryText(entry);
        if (!target) return false;
        if (isWordColorCjk(cleanCurrent)) {
            if (cjkMatchMode === 'exact') return target === cleanCurrent;
            if (cjkMatchMode === 'bidirectional-contains') return target.includes(cleanCurrent) || cleanCurrent.includes(target);
            return target.includes(cleanCurrent);
        }
        const targetWords = target.split(/\s+/).map(normalizeWordColorToken).filter(Boolean);
        const normalizedCurrent = normalizeWordColorToken(cleanCurrent);
        return Boolean(normalizedCurrent) && targetWords.includes(normalizedCurrent);
    });
    return resolveWordColorEntryColor(matched) || fallbackColor;
}

const FOLIUM_LYRIC_FORMATS = ['lrc', 'enhanced-lrc', 'yrc', 'qrc', 'krc', 'ttml', 'vtt', 'awlrc'];
const FOLIUM_LYRIC_TEXT_LIMIT = 1024 * 1024;
function checkOptionalLyricText(value, field) {
    if (value === undefined || value === null || value === '') return {};
    if (typeof value !== 'string') return { reason: `${field} must be a string` };
    if (value.length > FOLIUM_LYRIC_TEXT_LIMIT) return { reason: `${field} is longer than ${FOLIUM_LYRIC_TEXT_LIMIT} characters` };
    return { text: value };
}
function normalizeFoliumLyricsTrack(value) {
    if (!isRecord(value)) return { reason: 'not an object' };
    if (!FOLIUM_LYRIC_FORMATS.includes(value.format)) return { reason: `format must be one of ${FOLIUM_LYRIC_FORMATS.join(', ')}` };
    if (typeof value.text !== 'string' || !value.text.trim()) return { reason: 'text must be a non-empty string' };
    if (value.text.length > FOLIUM_LYRIC_TEXT_LIMIT) return { reason: `text is longer than ${FOLIUM_LYRIC_TEXT_LIMIT} characters` };
    const translation = checkOptionalLyricText(value.translationText, 'translationText');
    if (translation.reason) return { reason: translation.reason };
    const romanization = checkOptionalLyricText(value.romanizationText, 'romanizationText');
    if (romanization.reason) return { reason: romanization.reason };
    return { track: {
        format: value.format,
        text: value.text,
        ...(translation.text ? { translationText: translation.text } : {}),
        ...(romanization.text ? { romanizationText: romanization.text } : {}),
    } };
}

function createLyricsService(folium2, context) {
    return deepFreeze({
        getLineRenderEndTime(line) { return syncInvoke('lyrics', 'getLineRenderEndTime', { line: sanitize(line) }); },
        segmentWords(line) { return syncInvoke('lyrics', 'segmentWords', { line: sanitize(line) }); },
        getRecentCompletedLine(lines, lineIndex, time) { return syncInvoke('lyrics', 'getRecentCompletedLine', { lines: sanitize(lines) ?? [], lineIndex, time }); },
        getUpcomingLine(lines, lineIndex, time) { return syncInvoke('lyrics', 'getUpcomingLine', { lines: sanitize(lines) ?? [], lineIndex, time }); },
        getUpcomingLines(lines, lineIndex, count) { return syncInvoke('lyrics', 'getUpcomingLines', { lines: sanitize(lines) ?? [], lineIndex, count }); },
        buildWordColorRanges,
        resolveWordColor,
        ...(folium2 ? { isPureMusicText(text) { return syncInvoke('lyrics', 'isPureMusicText', { text: typeof text === 'string' ? text : null }); } } : {}),
        async parse(track) {
            const { track: checked, reason } = normalizeFoliumLyricsTrack(track);
            if (!checked) throw new TypeError(`invalid-lyrics-track: ${reason}`);
            return invoke('lyrics', 'parse', checked);
        },
        getLines() {
            if (context !== 'main') throw new Error(`lyrics-unavailable-in-${context}-context`);
            return syncInvoke('lyrics', 'getLines', {});
        },
        refresh() {
            if (context !== 'main') throw new Error(`lyrics-unavailable-in-${context}-context`);
            syncInvoke('lyrics', 'refresh', {});
        },
    });
}

function normalizeFontWeight(fontWeight) {
    if (typeof fontWeight !== 'number' || !Number.isFinite(fontWeight)) return null;
    const clamped = Math.min(900, Math.max(100, fontWeight));
    return Math.round(clamped / 10) * 10;
}

function resolveThemeFontWeight(theme, fallback) {
    return normalizeFontWeight(theme?.fontWeight) ?? fallback;
}

const SUGAR_SERIF_FAMILY = '"獅尾四季春加糖SC"';
const BUILTIN_FONT_STACKS = {
    sans: '"Inter", "Noto Sans CJK SC", "Noto Sans JP", "Source Han Sans SC", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Helvetica Neue", Arial, sans-serif',
    serif: `${SUGAR_SERIF_FAMILY}, "Iowan Old Style", "Noto Serif CJK SC", "Noto Serif JP", "Source Han Serif SC", "Songti SC", "STSong", "Georgia", serif`,
    mono: '"IBM Plex Mono", "Sarasa Mono SC", "Noto Sans Mono CJK SC", "Noto Sans Mono", "SFMono-Regular", Consolas, monospace',
};
const TRANSLATION_FONT_STACKS = {
    sans: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", "Inter", "Helvetica Neue", Arial, "Noto Sans CJK SC", "Source Han Sans SC", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Noto Sans JP", "Source Han Sans JP", "Hiragino Sans", "Yu Gothic", Meiryo, sans-serif',
    serif: `${SUGAR_SERIF_FAMILY}, "Folia Noto Serif SC", "Iowan Old Style", Georgia, "Times New Roman", "Noto Serif CJK SC", "Source Han Serif SC", "Songti SC", "STSong", "SimSun", "Noto Serif JP", "Source Han Serif JP", "Yu Mincho", "MS PMincho", serif`,
    mono: 'Consolas, "IBM Plex Mono", "SFMono-Regular", Menlo, Monaco, "Sarasa Mono SC", "Noto Sans Mono CJK SC", "SimHei", "DengXian", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans Mono CJK JP", "MS Gothic", monospace',
};
const CSS_GENERIC_FONT_FAMILIES = new Set(['serif','sans-serif','monospace','cursive','fantasy','system-ui','ui-serif','ui-sans-serif','ui-monospace','ui-rounded','emoji','math','fangsong']);
const quoteFontFamily = (fontFamily) => `"${fontFamily.replace(/["\\]/g, '\\$&')}"`;
const normalizeFontFamilyName = (fontFamily) => fontFamily.trim().replace(/^['"]|['"]$/g, '').trim();
const formatFontFamily = (fontFamily) => {
    const normalized = normalizeFontFamilyName(fontFamily);
    if (!normalized) return null;
    return CSS_GENERIC_FONT_FAMILIES.has(normalized.toLowerCase()) ? normalized : quoteFontFamily(normalized);
};
const normalizeFontFamilyStack = (fontFamilies) => {
    const seen = new Set();
    const stack = [];
    fontFamilies?.forEach((fontFamily) => {
        const normalized = normalizeFontFamilyName(fontFamily ?? '');
        if (!normalized) return;
        const key = normalized.toLocaleLowerCase();
        if (seen.has(key)) return;
        seen.add(key);
        stack.push(normalized);
    });
    return stack;
};
const buildCustomFontFamilyStack = (theme) => {
    const families = [...(theme.fontFamily ? [theme.fontFamily] : []), ...(theme.fontFamilyStack ?? [])];
    if (families.length === 0) return [];
    return normalizeFontFamilyStack(families).map(formatFontFamily).filter(Boolean);
};
const getBuiltinThemeFontStack = (fontStyle) => BUILTIN_FONT_STACKS[fontStyle] ?? BUILTIN_FONT_STACKS.sans;
const resolveThemeFontStack = (theme) => {
    const fallbackStack = getBuiltinThemeFontStack(theme.fontStyle);
    const custom = buildCustomFontFamilyStack(theme);
    return custom.length === 0 ? fallbackStack : `${custom.join(', ')}, ${fallbackStack}`;
};
const resolveThemeTranslationFontStack = (theme) => {
    const fallbackStack = TRANSLATION_FONT_STACKS[theme.fontStyle] ?? TRANSLATION_FONT_STACKS.sans;
    const custom = buildCustomFontFamilyStack(theme);
    return custom.length === 0 ? fallbackStack : `${custom.join(', ')}, ${fallbackStack}`;
};

function createThemeService(context) {
    const main = () => {
        if (context !== 'main') throw new Error(`theme-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        resolveFontStack(theme) { return resolveThemeFontStack(theme ?? {}); },
        resolveTranslationFontStack(theme) { return resolveThemeTranslationFontStack(theme ?? {}); },
        resolveFontWeight(theme, fallback) { return resolveThemeFontWeight(theme, fallback); },
        getCurrent() { main(); return syncInvoke('theme', 'getCurrent', {}); },
        getOverride() { main(); return syncInvoke('theme', 'getOverride', {}); },
        fromColors(colors) { return syncInvoke('theme', 'fromColors', { colors: sanitize(colors) }); },
        apply(theme) {
            requireApiPermission('theme.write');
            main();
            return invokeWrite('theme', 'apply', { theme: sanitize(theme) });
        },
        release() {
            requireApiPermission('theme.write');
            main();
            if (S.stopped) return false;
            return syncInvoke('theme', 'release', {});
        },
    });
}

function createEqualizerService(context) {
    const main = () => {
        if (context !== 'main') throw new Error(`equalizer-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        getState() { main(); return syncInvoke('equalizer', 'getState', {}); },
        setMode(mode) {
            requireApiPermission('equalizer.control');
            main();
            return invokeWrite('equalizer', 'setMode', { mode: sanitize(mode) });
        },
        applyCurve(gains) {
            requireApiPermission('equalizer.control');
            main();
            return invokeWrite('equalizer', 'applyCurve', { gains: sanitize(gains) });
        },
        releaseCurve() {
            requireApiPermission('equalizer.control');
            main();
            if (S.stopped) return false;
            return syncInvoke('equalizer', 'releaseCurve', {});
        },
    });
}

function createVisualizerService(context) {
    const main = () => {
        if (context !== 'main') throw new Error(`visualizer-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        getRenderQuality() { main(); return syncInvoke('visualizer', 'getRenderQuality', {}); },
        setRenderQuality(patch) {
            requireApiPermission('visualizer.renderQuality');
            main();
            return invokeWrite('visualizer', 'setRenderQuality', { patch: sanitize(patch) });
        },
        listModes() { main(); return syncInvoke('visualizer', 'listModes', {}); },
        getMode() { main(); return syncInvoke('visualizer', 'getMode', {}); },
        setMode(id) {
            requireApiPermission('visualizer.mode');
            main();
            return invokeWrite('visualizer', 'setMode', { id });
        },
        getTuning(mode) { main(); return syncInvoke('visualizer', 'getTuning', { mode }); },
        setTuning(mode, patch) {
            requireApiPermission('visualizer.tuning');
            main();
            return invokeWrite('visualizer', 'setTuning', { mode, patch: sanitize(patch) });
        },
        getBeatEffects() { main(); return syncInvoke('visualizer', 'getBeatEffects', {}); },
        setBeatEffects(patch) {
            requireApiPermission('visualizer.beatEffects');
            main();
            return invokeWrite('visualizer', 'setBeatEffects', { patch: sanitize(patch) });
        },
        listBackgrounds() { main(); return syncInvoke('visualizer', 'listBackgrounds', {}); },
        getBackground() { main(); return syncInvoke('visualizer', 'getBackground', {}); },
        setBackground(id) {
            requireApiPermission('visualizer.background');
            main();
            return invokeWrite('visualizer', 'setBackground', { id });
        },
        getAnimationIntensity() { main(); return syncInvoke('visualizer', 'getAnimationIntensity', {}); },
        setAnimationIntensity(value) {
            requireApiPermission('visualizer.animationIntensity');
            main();
            return invokeWrite('visualizer', 'setAnimationIntensity', { value });
        },
    });
}

function foliumOmniInvalid(problem) {
    return new TypeError(`invalid-arguments: ${problem}`);
}

const OMNI_MAX_QUERY_LENGTH = 200;
const OMNI_MAX_KEYS = 50;
const OMNI_SEARCH_PAGE = { fallback: 30, most: 50 };
const OMNI_LIST_PAGE = { fallback: 50, most: 100 };
const FOLIUM_COLLECTION_REF_PREFIX = 'collection-';

function omniOptionsOf(options) {
    if (options === undefined) return {};
    if (!isRecord(options)) throw foliumOmniInvalid('options must be an object');
    return options;
}

function omniSignalOf(options) {
    const signal = options.signal;
    if (signal !== undefined && (typeof AbortSignal === 'undefined' || !(signal instanceof AbortSignal))) {
        throw foliumOmniInvalid('options.signal must be an AbortSignal');
    }
    return signal;
}

function omniOptionalString(options, name) {
    const value = options[name];
    if (value === undefined) return null;
    if (typeof value !== 'string' || value === '') throw foliumOmniInvalid(`options.${name} must be a non-empty string`);
    return value;
}

function omniLimitOf(options, rules) {
    const limit = options.limit;
    if (limit === undefined) return rules.fallback;
    if (typeof limit !== 'number' || !Number.isFinite(limit)) throw foliumOmniInvalid('options.limit must be a finite number');
    return Math.min(rules.most, Math.max(1, Math.floor(limit)));
}

function omniPageOf(options, rules) {
    return { cursor: omniOptionalString(options, 'cursor'), limit: omniLimitOf(options, rules) };
}

function omniSongRefOf(song) {
    const ref = isRecord(song) ? song.ref : undefined;
    if (typeof ref !== 'string' || !ref.startsWith('song-')) throw foliumOmniInvalid('pass a song DTO that came from the host');
    return ref;
}

function omniCollectionRefOf(collection) {
    const ref = isRecord(collection) ? collection.ref : undefined;
    if (typeof ref !== 'string' || !ref.startsWith(FOLIUM_COLLECTION_REF_PREFIX)) throw foliumOmniInvalid('pass a collection DTO that came from the host');
    return ref;
}

function omniQueryOf(query) {
    if (typeof query !== 'string') throw foliumOmniInvalid('query must be a string');
    const trimmed = query.trim();
    if (trimmed.length === 0 || trimmed.length > OMNI_MAX_QUERY_LENGTH) {
        throw foliumOmniInvalid(`query must be 1-${OMNI_MAX_QUERY_LENGTH} characters after trimming`);
    }
    return trimmed;
}

function omniKeysOf(keys) {
    if (!Array.isArray(keys) || keys.length === 0 || keys.length > OMNI_MAX_KEYS) {
        throw foliumOmniInvalid(`keys must be an array of 1-${OMNI_MAX_KEYS} { source, id }`);
    }
    return keys.map((key, index) => {
        if (!isRecord(key) || typeof key.source !== 'string' || key.source === '' || typeof key.id !== 'string' || key.id === '') {
            throw foliumOmniInvalid(`keys[${index}] must be { source, id }, both non-empty strings`);
        }
        return deepFreeze({ source: key.source, id: key.id });
    });
}

function omniCollectionKeyOf(key) {
    if (!isRecord(key)
        || typeof key.source !== 'string' || key.source === ''
        || (key.kind !== 'album' && key.kind !== 'artist')
        || typeof key.id !== 'string' || key.id === '') {
        throw foliumOmniInvalid("key must be { source, kind: 'album' | 'artist', id }, source and id non-empty strings");
    }
    return deepFreeze({ source: key.source, kind: key.kind, id: key.id });
}

function createOmniService(context) {
    const unavailable = () => {
        if (context !== 'main') throw new Error(`omni-unavailable-in-${context}-context`);
    };
    return deepFreeze({
        listProviders() {
            unavailable();
            return syncInvoke('omni', 'listProviders', {});
        },
        async searchSongs(query, options) {
            unavailable();
            const checked = omniQueryOf(query);
            const given = omniOptionsOf(options);
            const providerId = omniOptionalString(given, 'providerId');
            const page = omniPageOf(given, OMNI_SEARCH_PAGE);
            omniSignalOf(given);
            return invoke('omni', 'searchSongs', { query: checked, providerId, page });
        },
        async resolveSongs(keys, options) {
            unavailable();
            const checked = omniKeysOf(keys);
            omniSignalOf(omniOptionsOf(options));
            return invoke('omni', 'resolveSongs', { keys: checked });
        },
        describeSong(song) {
            unavailable();
            return syncInvoke('omni', 'describeSong', { ref: omniSongRefOf(song) });
        },
        async getLyrics(song, options) {
            unavailable();
            const ref = omniSongRefOf(song);
            omniSignalOf(omniOptionsOf(options));
            return invoke('omni', 'getLyrics', { ref });
        },
        async getAlbum(song, options) {
            unavailable();
            const ref = omniSongRefOf(song);
            omniSignalOf(omniOptionsOf(options));
            return invoke('omni', 'getAlbum', { ref });
        },
        async getArtists(song, options) {
            unavailable();
            const ref = omniSongRefOf(song);
            omniSignalOf(omniOptionsOf(options));
            return invoke('omni', 'getArtists', { ref });
        },
        async resolveCollection(key, options) {
            unavailable();
            const checked = omniCollectionKeyOf(key);
            omniSignalOf(omniOptionsOf(options));
            return invoke('omni', 'resolveCollection', { key: checked });
        },
        async getTracks(collection, options) {
            unavailable();
            const ref = omniCollectionRefOf(collection);
            const given = omniOptionsOf(options);
            const page = omniPageOf(given, OMNI_LIST_PAGE);
            omniSignalOf(given);
            return invoke('omni', 'getTracks', { ref, page });
        },
        async getArtistAlbums(artist, options) {
            unavailable();
            const ref = omniCollectionRefOf(artist);
            const given = omniOptionsOf(options);
            const page = omniPageOf(given, OMNI_LIST_PAGE);
            omniSignalOf(given);
            return invoke('omni', 'getArtistAlbums', { ref, page });
        },
    });
}

function createAccountService(context) {
    return deepFreeze({
        getState(providerId) {
            if (context !== 'main') throw new Error(`account-unavailable-in-${context}-context`);
            if (providerId !== undefined && typeof providerId !== 'string') return null;
            return syncInvoke('account', 'getState', { providerId: providerId ?? null });
        },
    });
}

const FOLIUM_RPC_NAME_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/;
// The runtime calls this when a deferred rpc.call finishes executing in the main entry:
// exactly the boundary crossing upstream gets from the process split, reproduced as a later turn.
globalThis.__foliumRpcSettle = (id, ok, resultJson) => {
    const pending = S.pendingRpc.get(id);
    if (!pending) return;
    S.pendingRpc.delete(id);
    if (ok) {
        let value = null;
        try { value = JSON.parse(resultJson); } catch {}
        pending.resolve(value);
    } else {
        pending.reject(new Error(resultJson || 'rpc failed'));
    }
};

function createRpcService(context) {
    return deepFreeze({
        async call(name, ...args) {
            if (context !== 'main') return Promise.reject(new Error(`rpc-unavailable-in-${context}-context`));
            // Upstream this crosses the process boundary: the renderer's call never executes
            // the main entry inline, it queues and the answer comes back as a later turn. Here
            // both entries share one runtime thread, so the honest reproduction of that boundary
            // is deferral: the call is enqueued for the pump and this promise settles when the
            // main entry's answer comes back in a later job — never inside the caller's own job.
            // (A synchronous invoke would deadlock the thread against itself; the runtime once
            // refused it with rpc-reentrant-on-runtime-thread and every client rpc silently failed.)
            return new Promise((resolve, reject) => {
                const id = S.nextRpc++;
                S.pendingRpc.set(id, { resolve, reject });
                __foliumRpcDefer(id, name, jsonify(sanitize(args) ?? []));
            });
        },
        on(name, listener) {
            if (typeof name !== 'string' || !FOLIUM_RPC_NAME_PATTERN.test(name)) {
                throw new Error('rpc.on requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/');
            }
            if (typeof listener !== 'function') throw new TypeError('rpc.on requires a listener function');
            if (context !== 'main' || S.stopped) return () => {};
            let listeners = S.rpcListeners.get(name);
            if (!listeners) {
                listeners = [];
                S.rpcListeners.set(name, listeners);
            }
            const entry = { listener, removed: false };
            listeners.push(entry);
            return () => {
                entry.removed = true;
                const current = S.rpcListeners.get(name);
                if (!current) return;
                const index = current.indexOf(entry);
                if (index >= 0) current.splice(index, 1);
                if (current.length === 0) S.rpcListeners.delete(name);
            };
        },
    });
}

function createExperimental() {
    const available = {
        'omni.providers': deepFreeze({
            register(def) {
                if (S.stopped) return experimentalInert(def && def.id);
                return syncInvoke('experimental.omni', 'register', { provider: sanitize(def) ?? {} });
            },
        }),
        'omni.hooks': deepFreeze({
            on(type, handler, options) {
                if (type !== 'lyricsResolved' && type !== 'audioSourceResolved') {
                    throw new Error(`omni.hooks.on: unknown hook "${String(type)}"`);
                }
                if (S.stopped) return () => {};
                return createEventsService().on(`omni.${type}`, handler, options);
            },
        }),
        'ponder.targets': deepFreeze({
            register(def) {
                if (S.stopped) return experimentalInert(def && def.id);
                return syncInvoke('experimental.ponder', 'register', { target: sanitize(def) ?? {} });
            },
        }),
        'remote.actions': deepFreeze({
            register(def) {
                if (S.stopped) return experimentalInert(def && def.id, { invalidate() {} });
                return syncInvoke('experimental.remote', 'register', { actions: sanitize(def) ?? {} });
            },
        }),
        'platform.raw': deepFreeze({
            describe(provider) {
                if (S.stopped) return { supported: false };
                return syncInvoke('experimental.platform', 'describe', { provider });
            },
            request(provider, endpoint, params, options) {
                const failure = (code) => Object.assign(new Error(code), { code });
                if (typeof provider !== 'string' || typeof endpoint !== 'string') {
                    return Promise.reject(new TypeError('invalid-arguments: providerId and endpoint must be strings'));
                }
                const signal = options && typeof options === 'object' ? options.signal : undefined;
                if (signal !== undefined && (typeof AbortSignal !== 'function' || !(signal instanceof AbortSignal))) {
                    return Promise.reject(new TypeError('invalid-arguments: options.signal must be an AbortSignal'));
                }
                if (S.stopped) return Promise.reject(new Error('stopped: experimental platform.raw.request'));
                if (signal && signal.aborted) return Promise.reject(failure('aborted'));
                const answer = asyncInvoke('experimental.platform', 'request', { provider, endpoint, params: sanitize(params) ?? {} });
                if (!signal) return answer;
                // The AbortSignal itself cannot cross the worker boundary. Upstream's caller-visible
                // semantics can: the promise settles aborted immediately, while the host-side request's
                // transport lifetime remains an implementation detail of the provider runtime.
                return Promise.race([
                    answer,
                    new Promise((_, reject) => signal.addEventListener('abort', () => reject(failure('aborted')), { once: true })),
                ]);
            },
        }),
    };
    return new Proxy(deepFreeze(available), {
        get(target, property) {
            if (typeof property !== 'string') return undefined;
            if (!hasExperimental(property)) experimentalRefuse(property);
            if (!(property in target)) throw new Error(`experimental-unknown:${property}`);
            return target[property];
        },
    });
}

function timerApi() {
    const every = (ms, callback) => {
        active('every');
        if (typeof ms !== 'number' || !Number.isFinite(ms)) throw new TypeError('client every: ms must be a number');
        if (typeof callback !== 'function') throw new TypeError('client every: listener must be a function');
        const interval = Math.min(2147483647, Math.max(16, ms));
        const id = S.nextFrame++;
        S.frames.set(id, { interval, next: Date.now() + interval, callback, once: false });
        return () => { S.frames.delete(id); };
    };
    const onFrame = (callback) => {
        active('onFrame');
        if (typeof callback !== 'function') throw new TypeError('onFrame: callback must be a function');
        const id = S.nextFrame++;
        S.frames.set(id, { interval: 0, next: 0, callback, once: false, frame: true });
        return () => { S.frames.delete(id); };
    };
    const onResize = (callback) => {
        active('onResize');
        if (typeof callback !== 'function') throw new TypeError('onResize: callback must be a function');
        const id = S.nextFrame++;
        S.frames.set(id, { interval: 0, next: 0, callback, once: false, resize: true });
        return () => { S.frames.delete(id); };
    };
    const onDispose = (callback) => {
        if (typeof callback !== 'function') throw new TypeError('client onDispose: disposer must be a function');
        if (S.stopped) {
            try { callback(); } catch (error) { __foliumLog('warn', `dispose failed: ${error && error.message ? error.message : error}`); }
        } else {
            S.disposers.push(callback);
        }
    };
    return { every, onDispose };
}

function createApi(info) {
    const folium2 = Number(info.foliumVersion || 1) >= 2;
    const timers = timerApi();
    const api = {
        modId: info.id,
        host: deepFreeze({
            folium: deepFreeze(folium2
                ? { major: Number(String(info.hostFolium).split('.')[0] || 2), minor: Number(String(info.hostFolium).split('.')[1] || 0) }
                : { major: 1, minor: 10 }),
            folia: typeof info.hostFolia === 'string' ? info.hostFolia : null,
        }),
        env: deepFreeze({ context: info.context }),
        log: deepFreeze({
            info: (message, details) => __foliumLog('info', `${String(message)}${details === undefined ? '' : ` ${String(details)}`}`),
            warn: (message, details) => __foliumLog('warn', `${String(message)}${details === undefined ? '' : ` ${String(details)}`}`),
            error: (message, details) => __foliumLog('error', `${String(message)}${details === undefined ? '' : ` ${String(details)}`}`),
        }),
        registries: createRegistries(info.context),
        events: createEventsService(),
        playback: createPlaybackService(info.context),
        ui: createUiService(info.context),
        net: createNetService(Boolean(info.isSourceMod), info.context),
        storage: createStorageService(info.context),
        secrets: createSecretsService(info.context),
        rpc: createRpcService(info.context),
        lyrics: createLyricsService(folium2, info.context),
        theme: createThemeService(info.context),
        account: createAccountService(info.context),
        omni: createOmniService(info.context),
        equalizer: createEqualizerService(info.context),
        visualizer: createVisualizerService(info.context),
        every: timers.every,
        onDispose: timers.onDispose,
        experimental: createExperimental(),
    };
    if (folium2) {
        api.sources = createSourcesService(Boolean(info.isSourceMod), info.context);
        api.i18n = createI18nService(true);
    }
    return deepFreeze(api);
}

function runFunctionList(functions, phase) {
    const errors = [];
    for (const fn of functions.slice().reverse()) {
        try { fn(); } catch (error) { errors.push(`${phase}: ${error && error.message ? error.message : String(error)}`); }
    }
    return errors;
}

function teardownRuntimeState() {
    const errors = [];
    errors.push(...runFunctionList(S.disposers.splice(0), 'onDispose'));
    for (const [token] of Array.from(S.registry)) {
        try { __foliumUnregister('commands', token); } catch {}
        S.registry.delete(token);
    }
    for (const [token] of Array.from(S.sources)) {
        try { __foliumUnregisterSource(token); } catch {}
        S.sources.delete(token);
    }
    S.frames.clear();
    S.events.clear();
    S.secretListeners.clear();
    S.rpcListeners.clear();
    return errors;
}


function encodeBase64(text) {
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    let out = '';
    for (let index = 0; index < text.length; index += 3) {
        const a = text.charCodeAt(index) & 255;
        const hasB = index + 1 < text.length;
        const hasC = index + 2 < text.length;
        const b = hasB ? text.charCodeAt(index + 1) & 255 : 0;
        const c = hasC ? text.charCodeAt(index + 2) & 255 : 0;
        const bits = (a << 16) | (b << 8) | c;
        out += alphabet[(bits >> 18) & 63] + alphabet[(bits >> 12) & 63] + (hasB ? alphabet[(bits >> 6) & 63] : '=') + (hasC ? alphabet[bits & 63] : '=');
    }
    return out;
}

globalThis.console = deepFreeze({
    debug: (...args) => __foliumLog('debug', args.map((item) => typeof item === 'string' ? item : jsonify(item)).join(' ')),
    log: (...args) => __foliumLog('info', args.map((item) => typeof item === 'string' ? item : jsonify(item)).join(' ')),
    info: (...args) => __foliumLog('info', args.map((item) => typeof item === 'string' ? item : jsonify(item)).join(' ')),
    warn: (...args) => __foliumLog('warn', args.map((item) => typeof item === 'string' ? item : jsonify(item)).join(' ')),
    error: (...args) => __foliumLog('error', args.map((item) => typeof item === 'string' ? item : jsonify(item)).join(' ')),
});

globalThis.__foliumSetup = (infoText) => {
    S.info = parseJson(infoText, null);
    if (!S.info) throw new Error('runtime-protocol: invalid mod info');
    S.info.experimental = Array.isArray(S.info.experimental) ? S.info.experimental : [];
    S.info.sources = Array.isArray(S.info.sources) ? S.info.sources : [];
    S.api = createApi(S.info);
    return true;
};

globalThis.__foliumActivate = async (activateFunction) => {
    if (!S.info || !S.api) throw new Error('runtime-protocol: setup did not run');
    if (typeof activateFunction !== 'function') throw new TypeError('client.mjs must default-export activate(folium)');
    S.stopped = false;
    S.stopping = false;
    const disposer = await activateFunction(S.api);
    if (disposer !== undefined && typeof disposer !== 'function') throw new TypeError('activate(folium) must return undefined or a dispose function');
    S.disposer = disposer || null;
    S.activationDone = true;
    return jsonify({ ok: true });
};

globalThis.__foliumStop = () => {
    if (S.stopped) return jsonify({ errors: [] });
    S.stopping = true;
    S.stopped = true;
    const errors = [];
    if (S.disposer) {
        try { S.disposer(); } catch (error) { errors.push(`disposer: ${error && error.message ? error.message : String(error)}`); }
        S.disposer = null;
    }
    errors.push(...teardownRuntimeState());
    return jsonify({ errors });
};

globalThis.__foliumSecretChanged = (key) => {
    notifySecretListeners(key);
    return jsonify(true);
};

globalThis.__foliumInvokeSource = async (token, capability, member, argsText) => {
    if (S.stopped) throw new Error('stopped: source invocation');
    const source = S.sources.get(String(token));
    if (!source) throw new Error(`source is not registered in this runtime: ${String(token)}`);
    if (source.inert) throw new Error(`source is disabled: ${source.id}`);
    const object = capability === '$source' ? source.def : source.def.capabilities && source.def.capabilities[capability];
    if (!isRecord(object)) throw new Error(`source capability is unsupported: ${capability}`);
    const fn = object[member];
    if (typeof fn !== 'function') throw new Error(`source capability is unsupported: ${capability}.${member}`);
    const args = reviveHostValues(parseJson(argsText, []));
    const result = await fn.apply(object, Array.isArray(args) ? args : [args]);
    return jsonify(result);
};

globalThis.__foliumInvokeCommand = async (token, valuesText) => {
    if (S.stopped) throw new Error('stopped: command invocation');
    const entry = S.registry.get(String(token));
    if (!entry || entry.kind !== 'commands' || typeof entry.run !== 'function') throw new Error(`command is not registered in this runtime: ${String(token)}`);
    const payload = parseJson(valuesText, {});
    return jsonify(await entry.run(payload));
};

globalThis.__foliumSettingsChanged = (token, valuesText) => {
    const entry = S.registry.get(String(token));
    if (!entry || entry.kind !== 'settingsSections') return jsonify(false);
    const values = adoptSettingsValues(entry, entry.settingsSchema || [], parseJson(valuesText, {}));
    notifySettingsListeners(entry, values);
    return jsonify(true);
};

globalThis.__foliumEmit = (name, eventText) => {
    const listeners = S.events.get(name);
    if (!listeners || listeners.length === 0) return jsonify({ errors: [] });
    const event = parseJson(eventText, {});
    const errors = [];
    for (const registration of sortedEventListeners(listeners)) {
        try { registration.handler(sanitize(event)); } catch (error) { errors.push(error && error.message ? error.message : String(error)); }
    }
    return jsonify({ errors });
};


globalThis.__foliumRpcMessage = (name, payloadText) => {
    const listeners = S.rpcListeners.get(String(name));
    if (!listeners || listeners.length === 0) return jsonify({ errors: [] });
    const payload = sanitize(parseJson(payloadText, null));
    const errors = [];
    for (const entry of listeners.slice()) {
        if (entry.removed) continue;
        try { entry.listener(payload); } catch (error) { errors.push(error && error.message ? error.message : String(error)); }
    }
    return jsonify({ errors });
};

globalThis.__foliumInvokeHook = async (token, eventText, awaitHandler) => {
    if (S.stopped) throw new Error('stopped: hook invocation');
    let registration = null;
    let eventName = null;
    for (const [name, listeners] of S.events) {
        registration = listeners.find((entry) => entry.token === String(token)) || registration;
        if (registration) {
            eventName = name;
            break;
        }
    }
    if (!registration) throw new Error(`event handler is not registered in this runtime: ${String(token)}`);
    const event = parseJson(eventText, {});
    const incomingState = isRecord(event.__foliumHookState) ? event.__foliumHookState : null;
    delete event.__foliumHookState;
    let hookState = null;
    if (eventName === 'playback.beforePlay') {
        let cancelled = incomingState && incomingState.cancelled === true;
        let replacement = incomingState && Object.hasOwn(incomingState, 'replacement') ? incomingState.replacement : null;
        Object.defineProperty(event, 'cancelled', { enumerable: false, get: () => cancelled });
        Object.defineProperty(event, 'cancel', { enumerable: false, value: () => { cancelled = true; } });
        Object.defineProperty(event, 'replaceWith', { enumerable: false, value: (next) => { replacement = next; } });
        hookState = () => ({
            cancelled,
            ...(replacement !== null && replacement !== undefined ? { replacement: sanitize(replacement) } : {}),
        });
    }
    const errors = [];
    try {
        const result = registration.handler(event);
        if (awaitHandler) await result;
    } catch (error) {
        errors.push(error && error.message ? error.message : String(error));
    }
    return jsonify({ event: sanitize(event) ?? {}, errors, ...(hookState ? { hookState: hookState() } : {}) });
};

globalThis.__foliumTick = (now) => {
    if (S.stopped) return jsonify({ errors: [] });
    const errors = [];
    const time = typeof now === 'number' && Number.isFinite(now) ? now : Date.now();
    for (const [id, timer] of Array.from(S.frames)) {
        if (timer.frame || time >= timer.next) {
            try { timer.callback(time); } catch (error) { errors.push(error && error.message ? error.message : String(error)); }
            if (timer.frame) timer.next = time;
            else timer.next = time + timer.interval;
        }
    }
    return jsonify({ errors });
};

globalThis.__foliumSnapshot = () => jsonify({
    stopped: S.stopped,
    activationDone: S.activationDone,
    registries: Array.from(S.registry.keys()),
    sources: Array.from(S.sources.values()).map((source) => ({ token: source.token, id: source.id, localId: source.localId, inert: Boolean(source.inert) })),
    events: Array.from(S.events.keys()),
});
