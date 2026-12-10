use askama::Template;

#[derive(Template)]
#[template(path = "login.html")]
pub struct Login<'a> {
    pub csrf: &'a str,
    pub error: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "password.html")]
pub struct Password<'a> {
    pub csrf: &'a str,
    pub error: Option<&'a str>,
    pub sukses: bool,
}

pub struct Terakhir {
    pub nama: String,
    pub tahun: i16,
    pub nomor: String,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct Dashboard<'a> {
    pub nama: &'a str,
    pub total_surat: i64,
    pub total_bulan_ini: i64,
    pub total_batal: i64,
    pub terakhir: Vec<Terakhir>,
}
