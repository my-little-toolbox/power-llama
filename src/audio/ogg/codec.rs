//! What decodes the packets.

use opus_pure::{MAX_PACKET_SAMPLES, OpusDecoder, OpusMSDecoder, packet};
use oxideav_speex::{SpeexHeader, SpeexStreamDecoder};
use rodio::{ChannelCount, Sample, SampleRate};

/// Opus is always decoded at this rate, which is also that of its times.
const OPUS_RATE: u32 = 48000;

/// Where to find the channels of a frame, in the order of the other formats: front left, right,
/// center, bass, back, sides. `None` when they are already there. RFC 7845, section 5.1.1.2.
fn channel_order(channels: u8) -> Option<&'static [usize]> {
    match channels {
        3 => Some(&[0, 2, 1]),
        5 => Some(&[0, 2, 1, 3, 4]),
        6 => Some(&[0, 2, 1, 5, 3, 4]),
        7 => Some(&[0, 2, 1, 6, 5, 3, 4]),
        8 => Some(&[0, 2, 1, 7, 5, 6, 3, 4]),
        _ => None,
    }
}

pub struct Codec {
    decoder: Decoder,
    pub channels: ChannelCount,
    pub rate: SampleRate,
}

enum Decoder {
    Opus {
        decoder: Opus,
        /// Frames added by the encoder at the start.
        skipped: u16,
        gain: f32,
        order: Option<&'static [usize]>,
    },
    Speex {
        decoder: Box<SpeexStreamDecoder>,
        header: Box<SpeexHeader>,
    },
}

enum Opus {
    Plain(Box<OpusDecoder>),
    /// More than two channels.
    Surround(OpusMSDecoder),
}

impl Codec {
    /// From the first packet. `None`: it is something else.
    pub fn new(header: &[u8]) -> Option<Result<Self, String>> {
        if header.starts_with(b"OpusHead") {
            Some(Self::opus(header))
        } else if header.starts_with(b"Speex   ") {
            Some(Self::speex(header))
        } else {
            None
        }
    }

    /// RFC 7845, section 5.1.
    fn opus(header: &[u8]) -> Result<Self, String> {
        let &[
            version,
            count,
            skip_low,
            skip_high,
            _,
            _,
            _,
            _,
            gain_low,
            gain_high,
            family,
            ..,
        ] = &header[8..]
        else {
            return Err("the Opus header is too short".to_owned());
        };
        // The high half changes when old programs cannot read the file.
        if version >= 16 {
            return Err(format!("unknown version {version} of Opus files"));
        }
        let channels = ChannelCount::new(count.into()).ok_or("no channel")?;
        let rate = OPUS_RATE as i32;
        let decoder = if family == 0 {
            OpusDecoder::new(rate, count.into()).map(|decoder| Opus::Plain(Box::new(decoder)))
        } else {
            OpusMSDecoder::new(rate, count.into(), family).map(Opus::Surround)
        };
        // In 256ths of a decibel.
        let gain = f32::from(i16::from_le_bytes([gain_low, gain_high])) / 256.0;
        Ok(Self {
            decoder: Decoder::Opus {
                decoder: decoder.map_err(|e| e.to_string())?,
                skipped: u16::from_le_bytes([skip_low, skip_high]),
                gain: 10.0_f32.powf(gain / 20.0),
                order: channel_order(count).filter(|_| family == 1),
            },
            channels,
            rate: SampleRate::new(OPUS_RATE).unwrap(),
        })
    }

    fn speex(header: &[u8]) -> Result<Self, String> {
        let header = SpeexHeader::parse(header).map_err(|e| e.to_string())?;
        let decoder = SpeexStreamDecoder::for_header(&header).map_err(|e| e.to_string())?;
        let channels = if header.nb_channels == 2 { 2 } else { 1 };
        // Usually the rate of the decoder, but the file has the last word.
        let rate = SampleRate::new(header.rate)
            .or(SampleRate::new(decoder.output_rate_hz()))
            .ok_or("no sample rate")?;
        Ok(Self {
            decoder: Decoder::Speex {
                decoder: Box::new(decoder),
                header: Box::new(header),
            },
            channels: ChannelCount::new(channels).unwrap(),
            rate,
        })
    }

    /// Packets between the one given to `new` and the sound, such as the tags.
    pub fn headers(&self) -> usize {
        match &self.decoder {
            Decoder::Opus { .. } => 1,
            Decoder::Speex { header, .. } => 1 + header.extra_headers.min(16) as usize,
        }
    }

    /// Frames at the start that are not part of the sound.
    pub fn skipped(&self) -> i64 {
        match &self.decoder {
            Decoder::Opus { skipped, .. } => (*skipped).into(),
            Decoder::Speex { .. } => 0,
        }
    }

    /// Frames in a packet.
    pub fn duration(&self, data: &[u8]) -> i64 {
        let frames = match &self.decoder {
            Decoder::Opus { .. } => packet::samples(data, OPUS_RATE as i32).unwrap_or(0),
            Decoder::Speex { decoder, header } => {
                decoder.frame_samples() * header.frames_per_packet.clamp(1, 64) as usize
            }
        };
        frames as i64
    }

    pub fn reset(&mut self) {
        match &mut self.decoder {
            Decoder::Opus { decoder, .. } => {
                let _ = match decoder {
                    Opus::Plain(decoder) => decoder.reset_state(),
                    Opus::Surround(decoder) => decoder.reset_state(),
                };
            }
            Decoder::Speex { decoder, header } => {
                if let Ok(new) = SpeexStreamDecoder::for_header(header) {
                    **decoder = new;
                }
            }
        }
    }

    /// A damaged packet gives silence, for the times to stay right.
    pub fn decode(&mut self, packet: &[u8], block: &mut Vec<Sample>) {
        let channels = usize::from(self.channels.get());
        let decoded = match &mut self.decoder {
            Decoder::Opus {
                decoder,
                gain,
                order,
                ..
            } => {
                block.resize(MAX_PACKET_SAMPLES * channels, 0.0);
                let frames = match decoder {
                    Opus::Plain(decoder) => decoder.decode(packet, MAX_PACKET_SAMPLES, block),
                    Opus::Surround(decoder) => decoder.decode(packet, MAX_PACKET_SAMPLES, block),
                };
                block.truncate(frames.as_ref().map_or(0, |frames| frames * channels));
                block.iter_mut().for_each(|sample| *sample *= *gain);
                if let Some(order) = order {
                    let mut copy = [0.0; 8];
                    for frame in block.chunks_exact_mut(channels) {
                        copy[..channels].copy_from_slice(frame);
                        for (sample, &from) in frame.iter_mut().zip(*order) {
                            *sample = copy[from];
                        }
                    }
                }
                frames.is_ok()
            }
            Decoder::Speex { decoder, .. } => {
                let samples = if channels == 2 {
                    decoder.decode_packet_stereo_i16(packet)
                } else {
                    decoder.decode_packet_pcm_i16(packet)
                };
                let samples = samples.unwrap_or_default();
                block.extend(samples.iter().map(|&s| f32::from(s) / 32768.0));
                !samples.is_empty()
            }
        };
        if !decoded {
            block.clear();
            block.resize(self.duration(packet) as usize * channels, 0.0);
        }
    }
}
