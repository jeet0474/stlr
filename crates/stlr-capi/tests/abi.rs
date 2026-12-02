//! Struct layouts must match include/stlr.h (tests/c/smoke.c asserts the same sizes on the C side),
//! and the entry points must behave on bad input.

use std::mem::size_of;
use std::ptr::{null, null_mut};

use stlr::*;

#[test]
fn struct_sizes_match_the_header() {
    assert_eq!(size_of::<StlrInfo>(), 48);
    assert_eq!(size_of::<StlrTrack>(), 64);
    assert_eq!(size_of::<StlrDraw>(), 104);
    assert_eq!(size_of::<StlrFrame>(), 24);
    assert_eq!(size_of::<StlrRun>(), 16);
}

#[test]
fn bad_input_fails_cleanly() {
    let mut err = -1;
    unsafe {
        assert!(stlr_open_memory(null(), 0, &mut err).is_null());
        assert_eq!(err, STLR_ERR_ARGUMENT);
        let junk = b"definitely not an stlr file at all";
        assert!(stlr_open_memory(junk.as_ptr(), junk.len(), &mut err).is_null());
        assert_eq!(err, STLR_ERR_FORMAT);
        assert!(stlr_open_callback(None, null_mut(), 0, &mut err).is_null());
        assert_eq!(err, STLR_ERR_ARGUMENT);
        let mut info = std::mem::zeroed::<StlrInfo>();
        assert_eq!(stlr_get_info(null(), &mut info), STLR_ERR_ARGUMENT);
        stlr_close(null_mut());
        assert_eq!(std::ffi::CStr::from_ptr(stlr_last_error(null())).to_bytes(), b"");
    }
}
