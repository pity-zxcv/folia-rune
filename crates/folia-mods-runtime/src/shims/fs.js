// shims/fs.js — the node:fs surface, extracted from node_shims.js for parallel ownership
// (stream C, YTM-SANDBOX-AUDIT.md wall-5 split). ytm requires fs at module scope but only
// exercises it on sign-in and cache-janitor paths, both credential flows out of sandbox
// scope. There is no filesystem behind this surface: reads miss exactly the way an empty
// cache directory misses upstream, shaped like real Node errors (code/syscall/path, the
// message naming the call), because youtubei.js's Cache treats an ENOENT-coded rejection
// as cache-absent. Installs globalThis.__foliumShimFs.
(function () {
const enoent = (syscall, path) => {
    // Node truth: `ENOENT: no such file or directory, open 'C:\\path'` — coded, with the
    // syscall and the path as properties, an Error instance end to end.
    const error = new Error(`ENOENT: no such file or directory, ${syscall} '${path ?? ''}'`);
    error.code = 'ENOENT';
    error.syscall = syscall;
    error.path = path;
    error.errno = -4058;
    throw error;
};
const fsShim = {
    existsSync: () => false,
    promises: {
        lstat: async (path) => enoent('lstat', path),
        rm: async () => {},
        readdir: async () => [],
        writeFile: async () => {},
        rmdir: async () => {},
        mkdir: async () => undefined,
        unlink: async () => {},
        readFile: async (path) => enoent('open', path),
        stat: async (path) => enoent('stat', path),
    },
};

    globalThis.__foliumShimFs = fsShim;
})();
