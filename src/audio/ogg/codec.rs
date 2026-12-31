//! What decodes the packets.

use opus_pure::{MAX_PACKET_SAMPLES, OpusDecoder, OpusMSDecoder, packet};
use rodio::{ChannelCount, Sample, SampleRate};

use crate::audio::decoders::{self, Packets};
use crate::audio::equalizer::decibels;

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
    /// Of a plugin.
    Other(Box<Packets>),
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
        } else {
            Some(decoders::packets(header)?.map(|packets| Self {
                channels: packets.channels,
                rate: packets.rate,
                decoder: Decoder::Other(Box::new(packets)),
            }))
        }
    }

    pub fn knows(header: &[u8]) -> bool {
        header.starts_with(b"OpusHead") || decoders::knows_packets(header)
    }

    /// It may take long: not for the thread of the sound.
    pub fn is_of_plugin(&self) -> bool {
        matches!(self.decoder, Decoder::Other(_))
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
                gain: decibels(gain),
                order: channel_order(count).filter(|_| family == 1),
            },
            channels,
            rate: SampleRate::new(OPUS_RATE).unwrap(),
        })
    }

    /// Packets between the one given to `new` and the sound, such as the tags.
    pub fn headers(&self) -> usize {
        match &self.decoder {
            Decoder::Opus { .. } => 1,
            Decoder::Other(packets) => packets.headers,
        }
    }

    /// Frames at the start that are not part of the sound.
    pub fn skipped(&self) -> i64 {
        match &self.decoder {
            Decoder::Opus { skipped, .. } => (*skipped).into(),
            Decoder::Other(_) => 0,
        }
    }

    /// Frames in a packet.
    pub fn duration(&self, data: &[u8]) -> i64 {
        let frames = match &self.decoder {
            Decoder::Opus { .. } => packet::samples(data, OPUS_RATE as i32).unwrap_or(0),
            Decoder::Other(packets) => packets.frames as usize,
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
            Decoder::Other(packets) => packets.reset(),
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
            Decoder::Other(packets) => {
                packets.decode(packet, block);
                !block.is_empty()
            }
        };
        if !decoded {
            block.clear();
            block.resize(self.duration(packet) as usize * channels, 0.0);
        }
    }
}
