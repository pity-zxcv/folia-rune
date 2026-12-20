// crates/folia-mods-runtime/fixtures/fnmusic/client.mjs
// Minimal client entry for the fnmusic main-entry fixture: the real source's window logic is renderer-side
// and out of scope for the host-bridge fixture. This registers the declared source so activation completes;
// the fixture drives the main entry's api surface through rpc and media dispatch.
export default function activate(folium) {
    folium.sources.register({
        id: 'fnmusic',
        displayName: { 'zh-CN': '飞牛音乐', en: 'fnOS Music' },
        capabilities: {
            'playback.audio@1': {
                getAudioSource: async (song) => ({ url: `folia-mod://fnmusic/_media/stream?guid=${song.id}`, quality: 'standard' }),
            },
        },
    });
}
