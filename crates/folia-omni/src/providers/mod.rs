// Registry of the platform providers compiled in; each platform is a cargo feature named after its id.

#[cfg(feature = "bodian")]
pub(crate) mod bodian;
#[cfg(feature = "kugou")]
pub(crate) mod kugou;
#[cfg(feature = "navidrome")]
pub(crate) mod navidrome;
#[cfg(feature = "netease")]
pub(crate) mod netease;
#[cfg(feature = "qishui")]
pub(crate) mod qishui;
#[cfg(feature = "qq")]
pub(crate) mod qq;
#[cfg(feature = "spotify")]
pub(crate) mod spotify;
#[cfg(feature = "ytm")]
pub(crate) mod ytm;

use crate::Provider;

pub fn all(http: &reqwest::Client) -> Vec<Box<dyn Provider>> {
    vec![
        #[cfg(feature = "netease")]
        Box::new(netease::Netease::new(http.clone())),
        #[cfg(feature = "kugou")]
        Box::new(kugou::Kugou::new(http.clone())),
        #[cfg(feature = "qq")]
        Box::new(qq::Qq::new(http.clone())),
        #[cfg(feature = "bodian")]
        Box::new(bodian::Bodian::new(http.clone())),
        #[cfg(feature = "ytm")]
        Box::new(ytm::Ytm::new(http.clone())),
        #[cfg(feature = "spotify")]
        Box::new(spotify::Spotify::new(http.clone())),
        #[cfg(feature = "qishui")]
        Box::new(qishui::Qishui::new(http.clone())),
        #[cfg(feature = "navidrome")]
        Box::new(navidrome::Navidrome::new(http.clone())),
    ]
}
