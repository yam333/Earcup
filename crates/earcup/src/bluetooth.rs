//! Finding paired Bose products and opening their control channel.

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::sync::{Arc, Once};
use std::thread;

use windows_sys::Win32::Devices::Bluetooth::*;
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::core::GUID;

use crate::desktop::wide;
use crate::session::{Event, Found, Inbox, Link, Radio};

const SERIAL_PORT: GUID = GUID::from_u128(0x00001101_0000_1000_8000_00805f9b34fb);
/// Tried in turn when the serial port record leads nowhere.
const FALLBACK_CHANNELS: [u32; 3] = [2, 8, 9];

pub struct WindowsRadio;

impl Radio for WindowsRadio {
    fn find(&mut self) -> Vec<Found> {
        let mut found = Vec::new();
        unsafe {
            let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: 1,
                fReturnRemembered: 1,
                fReturnConnected: 1,
                ..zeroed()
            };
            let mut info: BLUETOOTH_DEVICE_INFO = zeroed();
            info.dwSize = size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            let handle = BluetoothFindFirstDevice(&search, &mut info);
            if handle.is_null() {
                return found;
            }
            loop {
                found.extend(describe(&info));
                if BluetoothFindNextDevice(handle, &mut info) == 0 {
                    break;
                }
            }
            BluetoothFindDeviceClose(handle);
        }
        found
    }

    fn attempts(&self) -> usize {
        1 + FALLBACK_CHANNELS.len()
    }

    fn open(&mut self, device: &Found, attempt: usize, inbox: Inbox) -> io::Result<Box<dyn Link>> {
        let channel = attempt.checked_sub(1).map(|n| FALLBACK_CHANNELS[n]);
        let socket = Arc::new(Socket::connect(device.address, channel)?);
        let reader = socket.clone();
        thread::spawn(move || {
            let mut buffer = [0u8; 1024];
            while let Ok(count @ 1..) = reader.receive(&mut buffer) {
                if !inbox.send(Event::Received(inbox.link, buffer[..count].to_vec())) {
                    return;
                }
            }
            inbox.send(Event::Closed(inbox.link));
        });
        Ok(Box::new(Connection(socket)))
    }
}

fn describe(info: &BLUETOOTH_DEVICE_INFO) -> Option<Found> {
    let address = unsafe { info.Address.Anonymous.ullLong };
    let end = info.szName.iter().position(|&c| c == 0).unwrap_or(info.szName.len());
    let name = String::from_utf16_lossy(&info.szName[..end]);
    let vendor = identity(address, "VID").map(|v| v as u16);
    let is_bose = match vendor {
        Some(vendor) => vendor == bmap::model::VENDOR_BLUETOOTH || vendor == bmap::model::VENDOR_USB,
        // Older products do not say who made them.
        None => bmap::model::made_by_bose(address) || name.to_lowercase().contains("bose"),
    };
    is_bose.then(|| Found {
        address,
        // Windows puts this in front of names it learned over Low Energy.
        name: name.strip_prefix("LE-").map(str::to_owned).unwrap_or(name),
        product: identity(address, "PID").map(|p| p as u16),
        connected: info.fConnected != 0,
    })
}

/// Windows keeps the vendor and product number it read while pairing.
fn identity(address: u64, value: &str) -> Option<u32> {
    let key = wide(&format!(r"SYSTEM\CurrentControlSet\Services\BTHPORT\Parameters\Devices\{address:012x}"));
    let (mut data, mut size) = (0u32, size_of::<u32>() as u32);
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    (status == 0).then_some(data)
}

struct Socket(SOCKET);

impl Socket {
    /// Without a channel number Windows looks up the serial port service. If
    /// the headphones are paired but idle, this also brings the connection up.
    fn connect(address: u64, channel: Option<u32>) -> io::Result<Socket> {
        static STARTUP: Once = Once::new();
        STARTUP.call_once(|| unsafe {
            WSAStartup(0x0202, &mut zeroed());
        });
        unsafe {
            let raw = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32);
            if raw == INVALID_SOCKET {
                return Err(last_error());
            }
            let socket = Socket(raw);
            let target = SOCKADDR_BTH {
                addressFamily: AF_BTH,
                btAddr: address,
                serviceClassId: if channel.is_none() { SERIAL_PORT } else { GUID::from_u128(0) },
                port: channel.unwrap_or(0),
            };
            let size = size_of::<SOCKADDR_BTH>() as i32;
            if connect(raw, &target as *const _ as *const SOCKADDR, size) == SOCKET_ERROR {
                return Err(last_error());
            }
            Ok(socket)
        }
    }

    fn receive(&self, buffer: &mut [u8]) -> io::Result<usize> {
        match unsafe { recv(self.0, buffer.as_mut_ptr(), buffer.len() as i32, 0) } {
            SOCKET_ERROR => Err(last_error()),
            count => Ok(count as usize),
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe { closesocket(self.0) };
    }
}

struct Connection(Arc<Socket>);

impl Link for Connection {
    fn send(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            match unsafe { send(self.0.0, bytes.as_ptr(), bytes.len() as i32, 0) } {
                SOCKET_ERROR => return Err(last_error()),
                count => bytes = &bytes[count as usize..],
            }
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Ends the reader's blocking receive; the last owner closes the socket.
        unsafe { shutdown(self.0.0, SD_BOTH) };
    }
}

fn last_error() -> io::Error {
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
