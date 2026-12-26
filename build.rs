//! Zero-dependency pure-Rust Windows x86_64 COFF `.rsrc` icon generator.
//! Embeds crisp 16x16, 32x32, and 48x48 multi-size icons directly into `LaptopVBass.exe`
//! so Explorer, Desktop shortcuts, Taskbar, and System Tray display the native waveform icon
//! on both `windows-gnu` (`rust-lld`) and `windows-msvc` (`link.exe`) without `windres`/`rc.exe`.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_os != "windows" || target_arch != "x86_64" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let obj_path = out_dir.join("laptopvbass_icon_rsrc.obj");

    let dib16 = build_icon_dib(16);
    let dib32 = build_icon_dib(32);
    let dib48 = build_icon_dib(48);
    let grp = build_group_icon_dir(&[(16, dib16.len(), 1), (32, dib32.len(), 2), (48, dib48.len(), 3)]);
    let coff = build_rsrc_coff_x64(&[&dib16, &dib32, &dib48], &grp);

    fs::write(&obj_path, coff).expect("failed to write icon COFF resource object");
    println!("cargo:rustc-link-arg-bin=LaptopVBass={}", obj_path.display());
}

/// Render an anti-aliased minimalist rounded-square blue waveform icon into a Windows 32-bit BGRA ICO DIB.
fn build_icon_dib(size: usize) -> Vec<u8> {
    let mut pixels = vec![[0u8; 4]; size * size]; // [B, G, R, A]
    let half = size as f32 * 0.5;
    let s = size as f32;

    for y in 0..size {
        for x in 0..size {
            // 2x2 supersampling for razor-sharp edges at 16/32/48 px
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..2 {
                for sx in 0..2 {
                    let px = x as f32 + 0.25 + 0.5 * sx as f32;
                    let py = y as f32 + 0.25 + 0.5 * sy as f32;

                    // Normalized coordinates in [-1, 1]
                    let nx_c = (px - half) / half;
                    let ny_c = (py - half) / half;

                    // Rounded square SDF in normalized [-1, 1] space
                    let extent = 0.88f32;
                    let radius = 0.40f32;
                    let qx = nx_c.abs() - (extent - radius);
                    let qy = ny_c.abs() - (extent - radius);
                    let dist_px = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius) * half;
                    let shape_a = (0.5 - dist_px).clamp(0.0, 1.0);
                    if shape_a <= 0.0 {
                        continue;
                    }

                    // Rich modern blue vertical gradient (#2563EB -> #3B82F6 -> #60A5FA subtle top highlight)
                    let grad = (1.0 - py / s).clamp(0.0, 1.0);
                    let bg_r = 37.0 + 26.0 * grad;
                    let bg_g = 99.0 + 39.0 * grad;
                    let bg_b = 235.0 + 14.0 * grad;

                    // Crisp bass-pulse waveform curve in center
                    let nx = px / s;
                    let env = (-((nx - 0.50) * 3.15).powi(2)).exp();
                    let wave_y = half - (0.21 * s) * ((nx - 0.18) * std::f32::consts::TAU * 1.45).sin() * env;
                    let stroke_half = (0.056 * s).max(0.95);
                    let wave_a = if (0.16..=0.84).contains(&nx) {
                        (stroke_half + 0.45 - (py - wave_y).abs()).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };

                    let r = bg_r * (1.0 - wave_a) + 255.0 * wave_a;
                    let g = bg_g * (1.0 - wave_a) + 255.0 * wave_a;
                    let b = bg_b * (1.0 - wave_a) + 255.0 * wave_a;

                    acc_r += r * shape_a;
                    acc_g += g * shape_a;
                    acc_b += b * shape_a;
                    acc_a += shape_a;
                }
            }

            if acc_a > 0.0 {
                let a = (acc_a * 0.25).clamp(0.0, 1.0);
                let r = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                let g = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                let b = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                let a8 = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[y * size + x] = [b, g, r, a8];
            }
        }
    }

    let and_row_bytes = ((size + 31) / 32) * 4;
    let xor_bytes = size * size * 4;
    let and_bytes = size * and_row_bytes;
    let mut out = Vec::with_capacity(40 + xor_bytes + and_bytes);

    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&(xor_bytes as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // Bottom-up BGRA XOR bitmap
    for y in (0..size).rev() {
        for x in 0..size {
            out.extend_from_slice(&pixels[y * size + x]);
        }
    }

    // Bottom-up 1-bit AND mask (bit=1 => transparent)
    for y in (0..size).rev() {
        let mut row = vec![0u8; and_row_bytes];
        for x in 0..size {
            if pixels[y * size + x][3] < 16 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }

    out
}

fn build_group_icon_dir(entries: &[(u8, usize, u16)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + entries.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    out.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (ICO)
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for &(dim, byte_len, res_id) in entries {
        out.push(dim); // bWidth
        out.push(dim); // bHeight
        out.push(0); // bColorCount
        out.push(0); // bReserved
        out.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        out.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        out.extend_from_slice(&(byte_len as u32).to_le_bytes()); // dwBytesInRes
        out.extend_from_slice(&res_id.to_le_bytes()); // nID
    }
    out
}

fn push_res_dir(buf: &mut Vec<u8>, id_entries: &[(u32, u32)]) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&(id_entries.len() as u16).to_le_bytes());
    for &(id, off) in id_entries {
        buf.extend_from_slice(&id.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }
}

fn push_res_data_entry(buf: &mut Vec<u8>, data_off: u32, data_size: u32) {
    buf.extend_from_slice(&data_off.to_le_bytes());
    buf.extend_from_slice(&data_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // CodePage
    buf.extend_from_slice(&0u32.to_le_bytes()); // Reserved
}

/// Emit a standards-compliant x86_64 COFF object file containing `.rsrc` with RT_ICON (3) and RT_GROUP_ICON (14).
fn build_rsrc_coff_x64(icons: &[&[u8]], group_dir: &[u8]) -> Vec<u8> {
    const DIR_BIT: u32 = 0x8000_0000;
    const LANG_EN_US: u32 = 0x0409;

    let n_icons = icons.len();
    let total_items = n_icons + 1;

    // Precompute exact section offsets:
    let off_root: u32 = 0; // 16 + 2*8 = 32
    let off_type3: u32 = off_root + 32; // 16 + n_icons*8
    let off_type14: u32 = off_type3 + 16 + (n_icons as u32) * 8; // 16 + 1*8 = 24
    let off_langs_start: u32 = off_type14 + 24;
    let off_datas_start: u32 = off_langs_start + (total_items as u32) * 24;
    let off_payload_start: u32 = (off_datas_start + (total_items as u32) * 16 + 3) & !3;

    // Lay out payloads with 4-byte alignment
    let mut payload_offsets = Vec::with_capacity(total_items);
    let mut cursor = off_payload_start;
    for icon in icons {
        payload_offsets.push((cursor, icon.len() as u32));
        cursor = (cursor + icon.len() as u32 + 3) & !3;
    }
    payload_offsets.push((cursor, group_dir.len() as u32));
    let _end_cursor = (cursor + group_dir.len() as u32 + 3) & !3;

    // Build `.rsrc` raw section bytes
    let mut rsrc = Vec::new();
    // Root directory (Type 3 = RT_ICON, Type 14 = RT_GROUP_ICON)
    push_res_dir(&mut rsrc, &[(3, DIR_BIT | off_type3), (14, DIR_BIT | off_type14)]);

    // Type 3 directory (IDs 1..=n_icons)
    let type3_entries: Vec<(u32, u32)> = (0..n_icons)
        .map(|i| ((i + 1) as u32, DIR_BIT | (off_langs_start + (i as u32) * 24)))
        .collect();
    push_res_dir(&mut rsrc, &type3_entries);

    // Type 14 directory (ID 1 = default exe icon)
    push_res_dir(
        &mut rsrc,
        &[(1, DIR_BIT | (off_langs_start + (n_icons as u32) * 24))],
    );

    // Language directories
    for i in 0..total_items {
        let data_entry_off = off_datas_start + (i as u32) * 16;
        push_res_dir(&mut rsrc, &[(LANG_EN_US, data_entry_off)]);
    }

    // IMAGE_RESOURCE_DATA_ENTRY records + record their relocation offsets
    let mut reloc_offsets = Vec::with_capacity(total_items);
    for &(p_off, p_len) in &payload_offsets {
        reloc_offsets.push(rsrc.len() as u32);
        push_res_data_entry(&mut rsrc, p_off, p_len);
    }

    while (rsrc.len() as u32) < off_payload_start {
        rsrc.push(0);
    }
    for icon in icons {
        rsrc.extend_from_slice(icon);
        while rsrc.len() % 4 != 0 {
            rsrc.push(0);
        }
    }
    rsrc.extend_from_slice(group_dir);
    while rsrc.len() % 4 != 0 {
        rsrc.push(0);
    }

    // Assemble x86_64 COFF object:
    // FileHeader (20) + SectionHeader (40) + RawData + Relocations (10*N) + SymbolTable (18*1) + StringTable (4)
    let raw_data_ptr: u32 = 20 + 40;
    let relocs_ptr: u32 = raw_data_ptr + rsrc.len() as u32;
    let symtab_ptr: u32 = relocs_ptr + (reloc_offsets.len() as u32) * 10;

    let mut coff = Vec::with_capacity(symtab_ptr as usize + 22);

    // COFF File Header (20 bytes)
    coff.extend_from_slice(&0x8664u16.to_le_bytes()); // Machine = AMD64
    coff.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    coff.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    coff.extend_from_slice(&symtab_ptr.to_le_bytes()); // PointerToSymbolTable
    coff.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    coff.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    coff.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // Section Header `.rsrc` (40 bytes)
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    coff.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    coff.extend_from_slice(&raw_data_ptr.to_le_bytes()); // PointerToRawData
    coff.extend_from_slice(&relocs_ptr.to_le_bytes()); // PointerToRelocations
    coff.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    coff.extend_from_slice(&(reloc_offsets.len() as u16).to_le_bytes()); // NumberOfRelocations
    coff.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    // IMAGE_SCN_CNT_INITIALIZED_DATA (0x40) | IMAGE_SCN_ALIGN_4BYTES (0x300000) | IMAGE_SCN_MEM_READ (0x40000000)
    coff.extend_from_slice(&0x4030_0040u32.to_le_bytes());

    // Raw `.rsrc` bytes
    coff.extend_from_slice(&rsrc);

    // Relocations: IMAGE_REL_AMD64_ADDR32NB (type 3) against symbol 0 (`.rsrc`)
    for r_off in reloc_offsets {
        coff.extend_from_slice(&r_off.to_le_bytes()); // VirtualAddress
        coff.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex
        coff.extend_from_slice(&3u16.to_le_bytes()); // Type = IMAGE_REL_AMD64_ADDR32NB
    }

    // Symbol Table: 1 section symbol for `.rsrc` (18 bytes)
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // Value
    coff.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    coff.extend_from_slice(&0u16.to_le_bytes()); // Type
    coff.push(3); // StorageClass = IMAGE_SYM_CLASS_STATIC
    coff.push(0); // NumberOfAuxSymbols

    // Empty String Table (4 bytes length field = 4)
    coff.extend_from_slice(&4u32.to_le_bytes());

    coff
}
