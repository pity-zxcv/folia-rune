use folia_lyrics::LyricSourceRegistry;
use folia_omni::{OnlineMusicProviderRegistry, ProviderRegistration, SourceDeclarations, declared_participants};
use serde_json::{json, Value};

#[test]
fn declared_participants_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/cross-declared-fixture.json")).expect("fixture");
    let mut lyrics = LyricSourceRegistry::new();
    lyrics.register_source(&json!({"id":"netease","labelKey":"n","platform":true,"metadataMatch":true,"needsConfiguredProvider":true}));
    lyrics.register_source(&json!({"id":"qq","labelKey":"q","platform":true,"needsAccount":true,"linesOnly":true}));
    lyrics.register_source(&json!({"id":"zsource","labelKey":"z","platform":false,"metadataMatch":true}));
    lyrics.register_fallback(&json!({"id":"netease","labelKey":"nf","platform":true,"metadataMatch":true}));
    lyrics.register_fallback(&json!({"id":"qq","labelKey":"qf","platform":true,"metadataMatch":true}));
    lyrics.register_fallback(&json!({"id":"kugou","labelKey":"kf","platform":true,"metadataMatch":true}));
    let mut declarations = SourceDeclarations::default();
    declarations.declare("xmeta",json!({"songs":{"access":"account","metadataMatch":true},"checksAvailability":true}));
    declarations.declare("xplain",json!({"songs":{"access":"anonymous","metadataMatch":false},"checksAvailability":false}));
    declarations.declare("qq",json!({"search":{"access":"anonymous"},"songs":{"access":"account","metadataMatch":true},"checksAvailability":false}));
    let mut providers = OnlineMusicProviderRegistry::default();
    for (id,auth) in [("xmeta",true),("qq",true),("netease",false)] {
        let mut provider = ProviderRegistration::new(id);
        provider.capabilities = json!({"auth":auth});
        providers.register(provider);
    }
    for feature in ["lyrics","metadata","search"] {
        assert_eq!(json!(declared_participants(feature,&mut lyrics,&declarations,&providers)), fixture[feature], "{feature}");
    }
}
