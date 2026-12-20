// shims/module_os.js — the node:module and node:os surfaces, extracted from node_shims.js
// for parallel ownership (stream C, YTM-SANDBOX-AUDIT.md wall-5 split). Installs
// globalThis.__foliumShimModule / __foliumShimOs.
(function () {
/* module.createRequire — vendor bundles use it to probe optional node internals inside
   try/catch (fflate's worker_threads detection) and to require builtins. Node truth: the
   argument is mandatory (a TypeError without one), the returned require carries resolve/
   cache/extensions like Node's, a missing module throws a MODULE_NOT_FOUND-coded error,
   and builtins resolve through the shim table. */
const moduleShim = {
    createRequire: (path) => {
        if (path === undefined) throw new TypeError('The "path" argument must be of type string or an instance of URL. Received undefined');
        const require2 = (spec) => {
            const builtin = globalThis.__nodeBuiltin(spec);
            if (builtin) return builtin;
            const error = new Error(`Cannot find module '${spec}'`);
            error.code = 'MODULE_NOT_FOUND';
            throw error;
        };
        require2.resolve = (spec) => {
            if (globalThis.__nodeBuiltin(spec)) return spec;
            const error = new Error(`Cannot find module '${spec}'`);
            error.code = 'MODULE_NOT_FOUND';
            throw error;
        };
        require2.cache = Object.create(null);
        require2.extensions = Object.create(null);
        return require2;
    },
};

/* os — static imports in vendor bundles, exercised only on node-server paths the sandbox
   never takes. Values are Windows truth (the host is a Windows desktop app): EOL is CRLF. */
const osShim = { platform: () => 'win32', EOL: '\r\n', tmpdir: () => '/tmp', homedir: () => '/', arch: () => 'x64' };

    globalThis.__foliumShimModule = moduleShim;
    globalThis.__foliumShimOs = osShim;
})();
