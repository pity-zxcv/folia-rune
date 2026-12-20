// Opus decoder registration for Symphonia: upstream Chromium plays ytm's WebM/Opus
// itags natively; Symphonia demuxes WebM but has no Opus codec, so this adapter
// supplies the codec behind the same decoder registry.

use rusty_opus::OpusDecoder as PureOpusDecoder;
use symphonia::core::audio::{AsGenericAudioBufferRef, AudioSpec, GenericAudioBuffer, GenericAudioBufferRef};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions, FinalizeResult};
use symphonia::core::codecs::registry::{RegisterableAudioDecoder, SupportedAudioCodec};
use symphonia::core::codecs::CodecInfo;
use symphonia::core::errors::{Result, decode_error, unsupported_error};
use symphonia::core::packet::PacketRef;

const OPUS_RATE: u32 = 48_000;
const OPUS_MAX_FRAME_MS: usize = 120;
const OPUS_MAX_FRAMES: usize = OPUS_RATE as usize * OPUS_MAX_FRAME_MS / 1000;

pub struct OpusDecoder {
    params: AudioCodecParameters,
    decoder: PureOpusDecoder,
    channels: usize,
    skip_frames: usize,
    pcm: Vec<f32>,
    buf: GenericAudioBuffer,
}

impl OpusDecoder {
    fn try_new(params: &AudioCodecParameters, _opts: &AudioDecoderOptions) -> Result<Self> {
        if params.codec != CODEC_ID_OPUS {
            return unsupported_error("opus: invalid codec");
        }
        let Some(channels) = params.channels.clone() else {
            return unsupported_error("opus: channels are required");
        };
        let channels_count = channels.count();
        if !(1..=2).contains(&channels_count) {
            return unsupported_error("opus: only mono and stereo are supported");
        }
        let decoder = match PureOpusDecoder::new(OPUS_RATE as i32, channels_count) {
            Ok(decoder) => decoder,
            Err(_) => return unsupported_error("opus: decoder could not be created"),
        };
        // Matroska stores the OpusHead as codec-private data. Bytes 10..12 are
        // the pre-skip in 48 kHz frames; Chromium's pipeline trims it before playback.
        let skip_frames = params.extra_data.as_deref().and_then(|data| {
            (data.len() >= 12 && &data[..8] == b"OpusHead").then(|| usize::from(u16::from_le_bytes([data[10], data[11]])))
        }).unwrap_or(0);
        let spec = AudioSpec::new(OPUS_RATE, channels);
        let buf = GenericAudioBuffer::new(symphonia::core::audio::sample::SampleFormat::F32, spec, OPUS_MAX_FRAMES);
        Ok(Self { params: params.clone(), decoder, channels: channels_count, skip_frames, pcm: Vec::new(), buf })
    }
}

impl AudioDecoder for OpusDecoder {
    fn reset(&mut self) {
        if let Ok(decoder) = PureOpusDecoder::new(OPUS_RATE as i32, self.channels) {
            self.decoder = decoder;
        }
        self.buf.clear();
    }

    fn codec_info(&self) -> &CodecInfo {
        &Self::supported_codecs()[0].info
    }

    fn codec_params(&self) -> &AudioCodecParameters {
        &self.params
    }

    fn decode_ref(&mut self, packet: &PacketRef<'_>) -> Result<GenericAudioBufferRef<'_>> {
        let needed = OPUS_MAX_FRAMES * self.channels;
        self.pcm.resize(needed, 0.0);
        let decoded = match self.decoder.decode(packet.data, OPUS_MAX_FRAMES, &mut self.pcm) {
            Ok(decoded) => decoded,
            Err(_) => return decode_error("opus: packet decode failed"),
        };
        let skip = self.skip_frames.min(decoded);
        self.skip_frames -= skip;
        let frames = decoded - skip;
        let channels = self.channels;
        self.buf.clear();
        self.buf.grow_capacity(frames.max(1));
        if let GenericAudioBuffer::F32(ref mut buf) = self.buf {
            buf.render_with(Some(frames), |index, planes| {
                let source = index + skip;
                for (channel, plane) in planes.iter_mut().enumerate() {
                    plane[index] = self.pcm[source * channels + channel];
                }
                Ok(())
            })?;
        }
        Ok(self.buf.as_generic_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> GenericAudioBufferRef<'_> {
        self.buf.as_generic_audio_buffer_ref()
    }
}

impl RegisterableAudioDecoder for OpusDecoder {
    fn try_registry_new(params: &AudioCodecParameters, opts: &AudioDecoderOptions) -> Result<Box<dyn AudioDecoder>> {
        Ok(Box::new(Self::try_new(params, opts)?))
    }

    fn supported_codecs() -> &'static [SupportedAudioCodec] {
        &[SupportedAudioCodec {
            id: CODEC_ID_OPUS,
            info: CodecInfo { short_name: "opus", long_name: "Opus", profiles: &[] },
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::audio::{Channels, Position};
    use symphonia::core::codecs::registry::RegisterableAudioDecoder as _;

    #[test]
    fn accepts_matroska_opus_parameters() {
        let mut extra = b"OpusHead".to_vec();
        extra.extend([1, 2, 40, 1, 128, 187, 0, 0, 0, 0, 0]);
        let mut params = AudioCodecParameters::new();
        params.codec = CODEC_ID_OPUS;
        params.sample_rate = Some(OPUS_RATE);
        params.channels = Some(Channels::from(Position::FRONT_LEFT | Position::FRONT_RIGHT));
        params.extra_data = Some(extra.into_boxed_slice());
        let decoder = OpusDecoder::try_registry_new(&params, &AudioDecoderOptions::default()).unwrap();
        assert_eq!(decoder.codec_params().codec, CODEC_ID_OPUS);
    }

    #[test]
    fn rejects_multichannel_opus() {
        let mut params = AudioCodecParameters::new();
        params.codec = CODEC_ID_OPUS;
        params.channels = Some(Channels::from(Position::FRONT_LEFT | Position::FRONT_RIGHT | Position::FRONT_CENTER));
        assert!(OpusDecoder::try_registry_new(&params, &AudioDecoderOptions::default()).is_err());
    }
}
