const KEYS: [&str; 16] = [
    "A", "B", "X", "Y", "LS", "RS", "L", "R", "ZL", "ZR", "PLUS", "MINUS", "LEFT", "UP", "RIGHT",
    "DOWN",
];
pub fn merge(keys: &mut Vec<&'static str>, axes: &mut [f32; 4]) -> bool {
    let mut values = [0.; 4];
    let mut buttons = 0;
    if !read(&mut values, &mut buttons) {
        return false;
    }
    for (i, name) in KEYS.into_iter().enumerate() {
        if buttons & (1 << i) != 0 && !keys.contains(&name) {
            keys.push(name);
        }
    }
    for (a, b) in axes.iter_mut().zip(values) {
        if b.abs() > 0.14 && b.abs() > a.abs() {
            *a = b.clamp(-1., 1.);
        }
    }
    true
}
#[cfg(target_os = "macos")]
fn read(v: &mut [f32; 4], b: &mut u32) -> bool {
    unsafe extern "C" {
        fn orbit_gamepad(axes: *mut f32, mask: *mut u32) -> i32;
    }
    unsafe { orbit_gamepad(v.as_mut_ptr(), b) > 0 }
}
#[cfg(target_os = "linux")]
fn read(v: &mut [f32; 4], b: &mut u32) -> bool {
    use libloading::Library;
    use std::{cell::RefCell, ffi::c_void};
    type Handle = *mut c_void;
    struct Pad {
        lib: Library,
        p: Handle,
    }
    impl Pad {
        unsafe fn init() -> Option<Self> {
            unsafe {
                let lib = Library::new("libSDL2-2.0.so.0").ok()?;
                if (lib
                    .get::<unsafe extern "C" fn(u32) -> i32>(b"SDL_InitSubSystem")
                    .ok()?)(0x2000)
                    != 0
                {
                    return None;
                }
                Some(Self {
                    lib,
                    p: std::ptr::null_mut(),
                })
            }
        }
        unsafe fn sample(&mut self, v: &mut [f32; 4], b: &mut u32) -> Option<()> {
            unsafe {
                macro_rules! fun {
                    ($sym:literal,$t:ty) => {
                        *self.lib.get::<$t>($sym).ok()?
                    };
                }
                (fun!(b"SDL_PumpEvents", unsafe extern "C" fn()))();
                if !self.p.is_null()
                    && (fun!(
                        b"SDL_GameControllerGetAttached",
                        unsafe extern "C" fn(Handle) -> i32
                    ))(self.p)
                        == 0
                {
                    (fun!(b"SDL_GameControllerClose", unsafe extern "C" fn(Handle)))(self.p);
                    self.p = std::ptr::null_mut();
                }
                if self.p.is_null() {
                    for i in 0..(fun!(b"SDL_NumJoysticks", unsafe extern "C" fn() -> i32))() {
                        self.p = (fun!(
                            b"SDL_GameControllerOpen",
                            unsafe extern "C" fn(i32) -> Handle
                        ))(i);
                        if !self.p.is_null() {
                            break;
                        }
                    }
                }
                if self.p.is_null() {
                    return None;
                }
                let axis = fun!(
                    b"SDL_GameControllerGetAxis",
                    unsafe extern "C" fn(Handle, i32) -> i16
                );
                let button = fun!(
                    b"SDL_GameControllerGetButton",
                    unsafe extern "C" fn(Handle, i32) -> u8
                );
                for i in 0..4 {
                    v[i] =
                        axis(self.p, i as i32) as f32 / if i % 2 == 1 { -32768. } else { 32768. };
                }
                for (i, j) in [1, 0, 3, 2, 7, 8, 9, 10, -1, -1, 6, 4, 13, 11, 14, 12]
                    .into_iter()
                    .enumerate()
                {
                    if j >= 0 && button(self.p, j) != 0 {
                        *b |= 1 << i;
                    }
                }
                if axis(self.p, 4) > 10000 {
                    *b |= 256;
                }
                if axis(self.p, 5) > 10000 {
                    *b |= 512;
                }
                Some(())
            }
        }
    }
    thread_local! {static PAD:RefCell<Option<Pad>>=RefCell::new(unsafe{Pad::init()});}
    PAD.with(|cell| {
        cell.borrow_mut()
            .as_mut()
            .is_some_and(|p| unsafe { p.sample(v, b).is_some() })
    })
}
#[cfg(windows)]
fn read(v:&mut [f32;4],b:&mut u32)->bool{
 use windows_sys::Win32::UI::Input::XboxController::*;
 let mut state=XINPUT_STATE::default();
 if !(0..4).any(|i|unsafe{XInputGetState(i,&mut state)==0}){return false}
 let pad=state.Gamepad;
 *v=[pad.sThumbLX,pad.sThumbLY,pad.sThumbRX,pad.sThumbRY].map(|v|v as f32/32768.);
 for(i,mask)in [0x2000,0x1000,0x8000,0x4000,64,128,256,512,0,0,16,32,4,1,8,2].into_iter().enumerate(){
 if pad.wButtons&mask!=0{*b|=1<<i}
 }
 if pad.bLeftTrigger>30{*b|=1<<8}if pad.bRightTrigger>30{*b|=1<<9}
 true
}
