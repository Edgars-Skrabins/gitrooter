use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;

use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
};

const KILLED: u32 = 1;

pub(crate) struct ProcessTree(OwnedHandle);

impl ProcessTree {
    pub(crate) fn of(child: &Child) -> Option<ProcessTree> {
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return None;
        }
        let tree = ProcessTree(unsafe { OwnedHandle::from_raw_handle(job) });
        let assigned = unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) };
        (assigned != 0).then_some(tree)
    }

    pub(crate) fn kill(&self) -> bool {
        unsafe { TerminateJobObject(self.0.as_raw_handle(), KILLED) != 0 }
    }
}
