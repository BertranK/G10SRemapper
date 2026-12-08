//! 빌드 시 외부 도구(`rc.exe`) 없이 순수 Rust `std`만으로
//! `[16, 24, 32, 48, 64, 128, 256]` 멀티 해상도 아이콘(`.res`)을 생성해 `G10SRemapper.exe`에 내장한다.

#[path = "src/icon_art.rs"]
mod icon_art;

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RES_MEMORY_FLAGS: u16 = 0x1030; // MOVEABLE | PURE | DISCARDABLE

fn push_ordinal_res_record(
    res: &mut Vec<u8>,
    res_type: u16,
    res_id: u16,
    mem_flags: u16,
    data: &[u8],
) {
    while res.len() % 4 != 0 {
        res.push(0);
    }
    res.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    res.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize (32 bytes with ordinal TYPE+NAME)
    res.extend_from_slice(&0xFFFFu16.to_le_bytes()); // TYPE sentinel
    res.extend_from_slice(&res_type.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes()); // NAME sentinel
    res.extend_from_slice(&res_id.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&mem_flags.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&0u16.to_le_bytes()); // LanguageId (neutral)
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}

fn build_windows_icon_res() -> Vec<u8> {
    let images = icon_art::build_icon_images(false);
    let mut res = Vec::with_capacity(64 * 1024);

    // 32-bit .res 파일 필수 선두 빈 헤더 (32 bytes, MemoryFlags=0)
    push_ordinal_res_record(&mut res, 0, 0, 0, &[]);

    // RT_ICON (정수 ID 1..=7)
    for (idx, (_sz, data)) in images.iter().enumerate() {
        let icon_id = (idx + 1) as u16;
        push_ordinal_res_record(&mut res, RT_ICON, icon_id, RES_MEMORY_FLAGS, data);
    }

    // RT_GROUP_ICON (정수 ID 1): NEWHEADER(6 bytes) + N * GRPICONDIRENTRY(14 bytes)
    let mut group = Vec::with_capacity(6 + images.len() * 14);
    group.extend_from_slice(&0u16.to_le_bytes()); // wReserved = 0
    group.extend_from_slice(&1u16.to_le_bytes()); // wResType = 1 (ICON)
    group.extend_from_slice(&(images.len() as u16).to_le_bytes()); // wResCount

    for (idx, (sz, data)) in images.iter().enumerate() {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        let icon_id = (idx + 1) as u16;
        group.push(dim); // bWidth
        group.push(dim); // bHeight
        group.push(0); // bColorCount
        group.push(0); // bReserved
        group.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        group.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        group.extend_from_slice(&(data.len() as u32).to_le_bytes()); // dwBytesInRes
        group.extend_from_slice(&icon_id.to_le_bytes()); // nId
    }

    push_ordinal_res_record(&mut res, RT_GROUP_ICON, 1, RES_MEMORY_FLAGS, &group);
    res
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");

    if env::var_os("CARGO_CFG_TARGET_OS").as_deref() != Some(std::ffi::OsStr::new("windows")) {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let res_path = out_dir.join("app_icon.res");
    let res_bytes = build_windows_icon_res();
    fs::write(&res_path, &res_bytes).expect("failed to write app_icon.res");

    println!("cargo:rustc-link-arg-bin=G10SRemapper={}", res_path.display());
}
