// crates/folia-mods-runtime/fixtures/fnmusic/index.cjs
// The compiled main entry of the canonical fnmusic source: upstream sources/fnmusic/main/index.ts is
// TypeScript whose only type-level content is annotations; this is its verbatim runtime logic in the
// CommonJS shape upstream's build produces. Kept in sync by hand — the comments are upstream's.
'use strict';

const { createFnmusicApiBridge } = require('./fnmusicApiBridge.cjs');

/** api.seal in the shape the bridge reads (Electron's safeStorage): it is what main.cjs handed in before. */
const sealAsSafeStorage = (seal) => ({
    isEncryptionAvailable: () => seal.available(),
    encryptString: (text) => Buffer.from(seal.seal(text), 'base64'),
    decryptString: (sealed) => seal.open(sealed.toString('base64')),
});

const record = (value) => (
    value && typeof value === 'object' && !Array.isArray(value) ? value : {}
);

/** A value the window handed in, as text: strings as they are, numbers too; anything else is empty. */
const text = (value) => (typeof value === 'string' ? value : typeof value === 'number' ? String(value) : '');

/** main 入口。 */
module.exports = function activate(api) {
    const bridge = createFnmusicApiBridge({
        store: api.legacy.store,
        safeStorage: sealAsSafeStorage(api.seal),
        mediaUrl: (name) => api.media.url(name),
    });
    api.media.serve('stream', (request) => bridge.serveStream(request));
    api.media.serve('cover', (request) => bridge.serveCover(request));
    api.rpc.handle('request', (operation, params) => {
        const values = record(params);
        switch (operation) {
            // deviceId is not handed in: the bridge keeps one (fnmusic-device-id) so a sign-in again is the same device.
            case 'login': return bridge.login({ base: text(values.base), username: text(values.username), password: text(values.password) });
            case 'logout': return bridge.logout();
            case 'request': return bridge.request({
                path: text(values.path),
                method: values.method === 'POST' ? 'POST' : 'GET',
                params: record(values.params),
                body: values.body !== null && values.body !== undefined ? values.body : undefined,
            });
            case 'stream': return bridge.stream({ trackId: text(values.trackId) });
            case 'coverUrl': return bridge.coverUrl({ coverId: text(values.coverId), size: Number(values.size) || undefined });
            case 'getStatus': return { ok: true, data: bridge.getStatus() };
            default: return { ok: false, error: { code: 'unsupported', message: `Unknown FnMusic operation: ${String(operation)}` } };
        }
    });
};
