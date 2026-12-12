//! Uang: format rupiah dan terbilang Bahasa Indonesia.
//! Semua nominal rupiah bulat (i64) — tidak ada sen, tidak ada float.

/// 22474620 -> "22.474.620"
pub fn rupiah(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

const SATUAN: [&str; 10] = [
    "", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan",
];

/// Bagian < 1000.
fn ratus(n: i64) -> String {
    let mut bagian = Vec::new();
    let r = n / 100;
    let s = (n % 100) / 10;
    let t = n % 10;

    if r > 0 {
        if r == 1 {
            bagian.push("seratus".to_string());
        } else {
            bagian.push(format!("{} ratus", SATUAN[r as usize]));
        }
    }
    match s {
        1 => match t {
            0 => bagian.push("sepuluh".into()),
            1 => bagian.push("sebelas".into()),
            _ => bagian.push(format!("{} belas", SATUAN[t as usize])),
        },
        _ => {
            if s > 1 {
                bagian.push(format!("{} puluh", SATUAN[s as usize]));
            }
            if t > 0 {
                bagian.push(SATUAN[t as usize].to_string());
            }
        }
    }
    bagian.join(" ")
}

/// 22474620 -> "dua puluh dua juta empat ratus tujuh puluh empat ribu enam ratus dua puluh"
pub fn terbilang_angka(n: i64) -> String {
    if n == 0 {
        return "nol".into();
    }
    if n < 0 {
        return format!("minus {}", terbilang_angka(-n));
    }

    const SKALA: [(i64, &str); 4] = [
        (1_000_000_000_000, "triliun"),
        (1_000_000_000, "miliar"),
        (1_000_000, "juta"),
        (1_000, "ribu"),
    ];

    let mut sisa = n;
    let mut bagian: Vec<String> = Vec::new();
    for (nilai, nama) in SKALA {
        if sisa >= nilai {
            let jml = sisa / nilai;
            sisa %= nilai;
            if nilai == 1_000 && jml == 1 {
                bagian.push("seribu".into());
            } else {
                bagian.push(format!("{} {nama}", terbilang_angka(jml)));
            }
        }
    }
    if sisa > 0 {
        bagian.push(ratus(sisa));
    }
    bagian.join(" ")
}

/// Untuk dokumen: "dua puluh dua juta ... rupiah"
pub fn terbilang_rupiah(n: i64) -> String {
    let t = terbilang_angka(n);
    let mut c = t.chars();
    let rapi = match c.next() {
        Some(h) => h.to_uppercase().collect::<String>() + c.as_str(),
        None => t,
    };
    format!("{rapi} rupiah")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_rupiah() {
        assert_eq!(rupiah(0), "0");
        assert_eq!(rupiah(999), "999");
        assert_eq!(rupiah(1000), "1.000");
        assert_eq!(rupiah(22474620), "22.474.620");
        assert_eq!(rupiah(27263446), "27.263.446");
    }

    #[test]
    fn terbilang_dasar() {
        assert_eq!(terbilang_angka(0), "nol");
        assert_eq!(terbilang_angka(1), "satu");
        assert_eq!(terbilang_angka(11), "sebelas");
        assert_eq!(terbilang_angka(20), "dua puluh");
        assert_eq!(terbilang_angka(100), "seratus");
        assert_eq!(terbilang_angka(1000), "seribu");
        assert_eq!(terbilang_angka(2500), "dua ribu lima ratus");
    }

    #[test]
    fn terbilang_invoice_asli() {
        // total invoice Term III Perum Borneo SKM yang ada di arsip
        assert_eq!(
            terbilang_angka(24946828),
            "dua puluh empat juta sembilan ratus empat puluh enam ribu delapan ratus dua puluh delapan"
        );
        assert_eq!(
            terbilang_rupiah(27263446),
            "Dua puluh tujuh juta dua ratus enam puluh tiga ribu empat ratus empat puluh enam rupiah"
        );
    }
}
