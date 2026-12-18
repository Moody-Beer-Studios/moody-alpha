//! MPEG-4 and QuickTime sound through the system's decoder (Audio Toolbox): AAC above all,
//! and whatever else the file holds that macOS reads. The file is opened as MPEG-4 whatever
//! its extension says, so that a `.mov`, which shares its structure, is read too.

use super::{Format, Sink, refused};
use crate::Error;
use objc2_audio_toolbox::{
    AudioFileClose, AudioFileID, AudioFileOpenURL, AudioFilePermissions, ExtAudioFileDispose, ExtAudioFileGetProperty,
    ExtAudioFileRead, ExtAudioFileRef, ExtAudioFileSetProperty, ExtAudioFileWrapAudioFileID, kAudioFileAAC_ADTSType,
    kAudioFileMPEG4Type, kExtAudioFileProperty_ClientDataFormat, kExtAudioFileProperty_FileDataFormat,
    kExtAudioFileProperty_FileLengthFrames,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked,
    kAudioFormatLinearPCM,
};
use objc2_core_foundation::CFURL;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{NonNull, null_mut};

/// Frames read a call.
const BLOCK: u32 = 8192;

/// An open file, closed when dropped.
struct Opened {
    file: AudioFileID,
    ext: ExtAudioFileRef,
    rate: u32,
    channels: u16,
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: both were opened by `open` and are not used after this.
        unsafe {
            if !self.ext.is_null() {
                ExtAudioFileDispose(self.ext);
            }
            AudioFileClose(self.file);
        }
    }
}

fn open(path: &Path) -> Result<Opened, Error> {
    let url = CFURL::from_file_path(path).ok_or_else(|| refused(path, "has a path macOS cannot open"))?;
    let unreadable = |status: i32| refused(path, &format!("has no sound macOS can read (error {status})"));
    // AAC on its own (ADTS) starts with a frame's sync; anything else is taken as MPEG-4.
    let mut head = [0u8; 2];
    let adts = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok()
        && head[0] == 0xFF
        && head[1] & 0xF6 == 0xF0;
    let hint = if adts { kAudioFileAAC_ADTSType } else { kAudioFileMPEG4Type };
    let mut file: AudioFileID = null_mut();
    // SAFETY: `file` is written on success and closed by `Opened`.
    let status = unsafe { AudioFileOpenURL(&url, AudioFilePermissions::ReadPermission, hint, NonNull::from(&mut file)) };
    if status != 0 {
        return Err(unreadable(status));
    }
    let mut opened = Opened { file, ext: null_mut(), rate: 0, channels: 0 };
    // SAFETY: the file is open; the wrapper is disposed before it is closed.
    let status = unsafe { ExtAudioFileWrapAudioFileID(file, false, NonNull::from(&mut opened.ext)) };
    if status != 0 {
        return Err(unreadable(status));
    }
    let mut stored = AudioStreamBasicDescription {
        mSampleRate: 0.0,
        mFormatID: 0,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: 0,
        mBytesPerFrame: 0,
        mChannelsPerFrame: 0,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
    get(&opened, kExtAudioFileProperty_FileDataFormat, &mut stored).map_err(unreadable)?;
    let channels = stored.mChannelsPerFrame;
    if channels == 0 || stored.mSampleRate < 1.0 {
        return Err(refused(path, "has no sound"));
    }
    // What the reads give: the file's rate and channels, interleaved 32-bit floats.
    let client = AudioStreamBasicDescription {
        mSampleRate: stored.mSampleRate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 4 * channels,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4 * channels,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let size = size_of::<AudioStreamBasicDescription>() as u32;
    // SAFETY: `client` lives across the call and is `size` bytes.
    let status = unsafe {
        ExtAudioFileSetProperty(opened.ext, kExtAudioFileProperty_ClientDataFormat, size, NonNull::from(&client).cast::<c_void>())
    };
    if status != 0 {
        return Err(unreadable(status));
    }
    opened.rate = stored.mSampleRate.round() as u32;
    opened.channels = channels as u16;
    Ok(opened)
}

fn get<T>(opened: &Opened, property: u32, value: &mut T) -> Result<(), i32> {
    let mut size = size_of::<T>() as u32;
    // SAFETY: `value` is `size` bytes and lives across the call.
    let status =
        unsafe { ExtAudioFileGetProperty(opened.ext, property, NonNull::from(&mut size), NonNull::from(value).cast::<c_void>()) };
    if status == 0 { Ok(()) } else { Err(status) }
}

pub(super) fn probe(path: &Path) -> Result<Format, Error> {
    let opened = open(path)?;
    let mut frames = 0i64;
    get(&opened, kExtAudioFileProperty_FileLengthFrames, &mut frames)
        .map_err(|status| refused(path, &format!("does not say its length (error {status})")))?;
    Ok(Format { rate: opened.rate, channels: opened.channels, frames: frames.max(0) as u64 })
}

pub(super) fn decode(path: &Path, sink: &mut Sink) -> Result<(), Error> {
    let opened = open(path)?;
    let channels = opened.channels as usize;
    let mut block = vec![0f32; BLOCK as usize * channels];
    loop {
        let mut frames = BLOCK;
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: channels as u32,
                mDataByteSize: (block.len() * 4) as u32,
                mData: block.as_mut_ptr().cast::<c_void>(),
            }],
        };
        // SAFETY: the list points into `block`, which holds `frames` frames.
        let status = unsafe { ExtAudioFileRead(opened.ext, NonNull::from(&mut frames), NonNull::from(&mut list)) };
        if status != 0 {
            return Err(refused(path, &format!("could not be decoded (error {status})")));
        }
        if frames == 0 {
            return Ok(());
        }
        sink(opened.rate, opened.channels, &block[..frames as usize * channels])?;
    }
}
