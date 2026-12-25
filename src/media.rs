//! An AVAssetReader is confined to its owning layer. It keeps at most the
//! chosen image and one lookahead sample between requests, even on long clips.
use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
};

unsafe extern "C" {
    fn tf_media_open(
        path: *const c_char,
        duration: *mut f64,
        error: *mut u8,
        cap: usize,
    ) -> *mut c_void;
    fn tf_media_frame(reader: *mut c_void, seconds: f64, error: *mut u8, cap: usize)
    -> *mut c_void;
    fn tf_media_close(reader: *mut c_void);
    fn CGImageRelease(image: *mut c_void);
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
}

pub(crate) struct Video {
    reader: NonNull<c_void>,
    duration: f64,
}

pub(crate) struct Frame(NonNull<c_void>);

fn checked(ptr: *mut c_void, error: &[u8]) -> Result<NonNull<c_void>, String> {
    NonNull::new(ptr).ok_or_else(|| {
        let n = error.iter().position(|&b| b == 0).unwrap_or(error.len());
        String::from_utf8_lossy(&error[..n]).into_owned()
    })
}

impl Video {
    pub fn open(path: &Path) -> Result<Self, String> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let mut error = [0; 1024];
        let mut duration = 0.;
        // The bridge retains the new source, and copies the URL for later seeks.
        let ptr = unsafe {
            tf_media_open(
                path.as_ptr(),
                &mut duration,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        Ok(Self {
            reader: checked(ptr, &error)?,
            duration,
        })
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn frame(&self, seconds: f64) -> Result<Frame, String> {
        let mut error = [0; 1024];
        // NonNull keeps the reader !Send and !Sync. The decoder only mutates
        // opaque native state. Each successful call returns a retained CGImage.
        let ptr = unsafe {
            tf_media_frame(
                self.reader.as_ptr(),
                seconds,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        checked(ptr, &error).map(Frame)
    }
}

impl Frame {
    pub fn size(&self) -> [f64; 2] {
        // SAFETY: the retained image is valid and includes track rotation.
        unsafe {
            [
                CGImageGetWidth(self.as_ptr()) as f64,
                CGImageGetHeight(self.as_ptr()) as f64,
            ]
        }
    }

    pub fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { CGImageRelease(self.as_ptr()) }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { tf_media_close(self.reader.as_ptr()) }
    }
}
