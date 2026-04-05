use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use eframe::{
    egui::{
        self, CentralPanel, Color32, ColorImage, ComboBox, Context as EguiContext, DragValue,
        RichText, ScrollArea, Slider, TextureHandle, TextureOptions, Ui, ViewportBuilder,
    },
    App, CreationContext, Frame, NativeOptions,
};
use image::{
    codecs::{jpeg::JpegEncoder, webp::WebPEncoder},
    imageops::{overlay, FilterType},
    DynamicImage, ImageEncoder, ImageFormat, Rgba, RgbaImage,
};
use qrcode::{canvas, Color as QrColor, EcLevel, QrCode};
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
use tiny_skia::{Color, FillRule, Paint, Path as SkPath, PathBuilder, Pixmap, Rect, Transform};

fn main() -> Result<()> {
    let startup_file = std::env::args().nth(1).map(PathBuf::from);

    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("QR Studio")
            .with_inner_size([1520.0, 940.0])
            .with_min_inner_size([1240.0, 760.0]),
        ..Default::default()
    };

    eframe::run_native(
        "QR Studio",
        options,
        Box::new(move |cc| {
            Ok(Box::new(QrStudioApp::new_with_startup_file(
                cc,
                startup_file.clone(),
            )))
        }),
    )
    .map_err(|e| anyhow!("Uygulama başlatılamadı: {e}"))?;

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppTab {
    Content,
    Style,
    Logo,
    Export,
    Project,
}

impl AppTab {
    fn all() -> [Self; 5] {
        [
            Self::Content,
            Self::Style,
            Self::Logo,
            Self::Export,
            Self::Project,
        ]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Content => "İçerik",
            Self::Style => "Stil",
            Self::Logo => "Logo",
            Self::Export => "Dışa Aktar",
            Self::Project => "Proje",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ModuleShape {
    Square,
    Rounded,
    Circle,
}

impl ModuleShape {
    fn all() -> [Self; 3] {
        [Self::Square, Self::Rounded, Self::Circle]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Rounded => "Rounded",
            Self::Circle => "Circle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum FinderStyle {
    MatchQr,
    Square,
    Rounded,
    Circle,
}

impl FinderStyle {
    fn all() -> [Self; 4] {
        [Self::MatchQr, Self::Square, Self::Rounded, Self::Circle]
    }

    fn label(self) -> &'static str {
        match self {
            Self::MatchQr => "QR ile aynı",
            Self::Square => "Square",
            Self::Rounded => "Rounded",
            Self::Circle => "Circle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum LogoShape {
    Square,
    Rounded,
    Circle,
}

impl LogoShape {
    fn all() -> [Self; 3] {
        [Self::Square, Self::Rounded, Self::Circle]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Rounded => "Rounded",
            Self::Circle => "Circle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum OutputFormatChoice {
    Png,
    Jpg,
    Webp,
    Svg,
}

impl OutputFormatChoice {
    fn all() -> [Self; 4] {
        [Self::Png, Self::Jpg, Self::Webp, Self::Svg]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpg => "JPG",
            Self::Webp => "WebP",
            Self::Svg => "SVG",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Svg => "svg",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Rgba8 {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl Rgba8 {
    fn from_color32(c: Color32) -> Self {
        Self {
            r: c.r(),
            g: c.g(),
            b: c.b(),
            a: c.a(),
        }
    }

    fn to_skia(self) -> Color {
        Color::from_rgba8(self.r, self.g, self.b, self.a)
    }

    fn to_img(self) -> Rgba<u8> {
        Rgba([self.r, self.g, self.b, self.a])
    }

    fn to_hex_rgb(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct SavedColor {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl SavedColor {
    fn from_color32(c: Color32) -> Self {
        Self {
            r: c.r(),
            g: c.g(),
            b: c.b(),
            a: c.a(),
        }
    }

    fn to_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }
}

#[derive(Debug, Clone)]
struct LogoPlacement {
    x: u32,
    y: u32,
    size: u32,
}

#[derive(Debug, Clone)]
struct QrRenderConfig {
    data: String,
    size: u32,
    margin: u32,

    qr_color: Color32,
    bg_color: Color32,

    finder_color_enabled: bool,
    finder_color: Color32,

    module_shape: ModuleShape,
    finder_style: FinderStyle,
    rounded_radius_ratio: f32,

    logo_path: Option<PathBuf>,
    logo_scale: f32,
    logo_padding: u32,
    logo_bg_color: Color32,
    logo_shape: LogoShape,
    logo_card_radius: u32,

    output_format: OutputFormatChoice,
    jpeg_quality: u8,
}

impl Default for QrRenderConfig {
    fn default() -> Self {
        Self {
            data: "https://example.com".to_owned(),
            size: 1200,
            margin: 4,

            qr_color: Color32::from_rgb(0, 0, 0),
            bg_color: Color32::from_rgb(255, 255, 255),

            finder_color_enabled: false,
            finder_color: Color32::from_rgb(0, 0, 0),

            module_shape: ModuleShape::Square,
            finder_style: FinderStyle::MatchQr,
            rounded_radius_ratio: 0.22,

            logo_path: None,
            logo_scale: 0.22,
            logo_padding: 28,
            logo_bg_color: Color32::from_rgb(255, 255, 255),
            logo_shape: LogoShape::Rounded,
            logo_card_radius: 26,

            output_format: OutputFormatChoice::Png,
            jpeg_quality: 92,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectFile {
    data: String,
    size: u32,
    margin: u32,

    qr_color: SavedColor,
    bg_color: SavedColor,

    finder_color_enabled: bool,
    finder_color: SavedColor,

    module_shape: ModuleShape,
    finder_style: FinderStyle,
    rounded_radius_ratio: f32,

    logo_path: Option<String>,
    logo_scale: f32,
    logo_padding: u32,
    logo_bg_color: SavedColor,
    logo_shape: LogoShape,
    logo_card_radius: u32,

    output_format: OutputFormatChoice,
    jpeg_quality: u8,
}

impl From<&QrRenderConfig> for ProjectFile {
    fn from(cfg: &QrRenderConfig) -> Self {
        Self {
            data: cfg.data.clone(),
            size: cfg.size,
            margin: cfg.margin,
            qr_color: SavedColor::from_color32(cfg.qr_color),
            bg_color: SavedColor::from_color32(cfg.bg_color),
            finder_color_enabled: cfg.finder_color_enabled,
            finder_color: SavedColor::from_color32(cfg.finder_color),
            module_shape: cfg.module_shape,
            finder_style: cfg.finder_style,
            rounded_radius_ratio: cfg.rounded_radius_ratio,
            logo_path: cfg.logo_path.as_ref().map(|p| p.to_string_lossy().to_string()),
            logo_scale: cfg.logo_scale,
            logo_padding: cfg.logo_padding,
            logo_bg_color: SavedColor::from_color32(cfg.logo_bg_color),
            logo_shape: cfg.logo_shape,
            logo_card_radius: cfg.logo_card_radius,
            output_format: cfg.output_format,
            jpeg_quality: cfg.jpeg_quality,
        }
    }
}

impl From<ProjectFile> for QrRenderConfig {
    fn from(p: ProjectFile) -> Self {
        Self {
            data: p.data,
            size: p.size,
            margin: p.margin,
            qr_color: p.qr_color.to_color32(),
            bg_color: p.bg_color.to_color32(),
            finder_color_enabled: p.finder_color_enabled,
            finder_color: p.finder_color.to_color32(),
            module_shape: p.module_shape,
            finder_style: p.finder_style,
            rounded_radius_ratio: p.rounded_radius_ratio,
            logo_path: p.logo_path.map(PathBuf::from),
            logo_scale: p.logo_scale,
            logo_padding: p.logo_padding,
            logo_bg_color: p.logo_bg_color.to_color32(),
            logo_shape: p.logo_shape,
            logo_card_radius: p.logo_card_radius,
            output_format: p.output_format,
            jpeg_quality: p.jpeg_quality,
        }
    }
}

struct QrStudioApp {
    cfg: QrRenderConfig,
    active_tab: AppTab,
    preview_image: Option<DynamicImage>,
    preview_texture: Option<TextureHandle>,
    status: String,
    dirty: bool,
}

impl QrStudioApp {
    fn new_with_startup_file(cc: &CreationContext<'_>, startup_file: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_pixels_per_point(1.2);

        let mut app = Self {
            cfg: QrRenderConfig::default(),
            active_tab: AppTab::Content,
            preview_image: None,
            preview_texture: None,
            status: "Hazır".to_owned(),
            dirty: true,
        };

        if let Some(path) = startup_file {
            if path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
            {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(project) = serde_json::from_str::<ProjectFile>(&content) {
                        app.cfg = project.into();
                        app.status = format!("Başlangıçta proje açıldı: {}", path.display());
                    }
                }
            }
        }

        if let Err(e) = app.regenerate_preview(&cc.egui_ctx) {
            app.status = format!("İlk önizleme hatası: {e}");
        }

        app
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn regenerate_preview(&mut self, ctx: &EguiContext) -> Result<()> {
        let img = render_qr_raster(&self.cfg)?;
        let texture = dynamic_image_to_texture(ctx, "qr_preview_texture", &img)?;
        self.preview_image = Some(img);
        self.preview_texture = Some(texture);
        self.status = "Önizleme güncellendi".to_owned();
        self.dirty = false;
        Ok(())
    }

    fn save_current(&mut self) -> Result<()> {
        let default_name = format!("qr_output.{}", self.cfg.output_format.extension());

        let Some(path) = FileDialog::new()
            .set_title("QR Kaydet")
            .set_file_name(&default_name)
            .add_filter("Desteklenen dosyalar", &["png", "jpg", "jpeg", "webp", "svg"])
            .save_file()
        else {
            self.status = "Kaydetme iptal edildi".to_owned();
            return Ok(());
        };

        let out_path = ensure_extension(path, self.cfg.output_format.extension());

        match self.cfg.output_format {
            OutputFormatChoice::Svg => {
                let svg = render_qr_svg(&self.cfg)?;
                let mut f = File::create(&out_path)
                    .with_context(|| format!("Dosya oluşturulamadı: {}", out_path.display()))?;
                f.write_all(svg.as_bytes())
                    .with_context(|| format!("SVG yazılamadı: {}", out_path.display()))?;
            }
            _ => {
                let img = if let Some(img) = &self.preview_image {
                    img.clone()
                } else {
                    render_qr_raster(&self.cfg)?
                };
                save_raster_image(&img, &out_path, self.cfg.output_format, self.cfg.jpeg_quality)?;
            }
        }

        self.status = format!("Kaydedildi: {}", out_path.display());
        Ok(())
    }

    fn save_project(&mut self) -> Result<()> {
        let Some(path) = FileDialog::new()
            .set_title("Projeyi Kaydet")
            .set_file_name("qr_project.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            self.status = "Proje kaydetme iptal edildi".to_owned();
            return Ok(());
        };

        let payload = ProjectFile::from(&self.cfg);
        let json = serde_json::to_string_pretty(&payload).context("JSON oluşturulamadı")?;
        std::fs::write(&path, json)
            .with_context(|| format!("Proje dosyası yazılamadı: {}", path.display()))?;

        self.status = format!("Proje kaydedildi: {}", path.display());
        Ok(())
    }

    fn load_project(&mut self, ctx: &EguiContext) -> Result<()> {
        let Some(path) = FileDialog::new()
            .set_title("Proje Aç")
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            self.status = "Proje açma iptal edildi".to_owned();
            return Ok(());
        };

        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Proje dosyası okunamadı: {}", path.display()))?;
        let project: ProjectFile =
            serde_json::from_str(&content).context("Proje JSON parse edilemedi")?;

        self.cfg = project.into();
        self.mark_dirty();
        self.regenerate_preview(ctx)?;
        self.status = format!("Proje yüklendi: {}", path.display());
        Ok(())
    }

    fn pick_logo(&mut self) {
        let file = FileDialog::new()
            .set_title("Logo Seç")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
            .pick_file();

        if let Some(path) = file {
            self.cfg.logo_path = Some(path.clone());
            self.status = format!("Logo seçildi: {}", path.display());
            self.mark_dirty();
        }
    }

    fn clear_logo(&mut self) {
        self.cfg.logo_path = None;
        self.status = "Logo kaldırıldı".to_owned();
        self.mark_dirty();
    }

    fn apply_preset_classic(&mut self) {
        self.cfg.qr_color = Color32::BLACK;
        self.cfg.bg_color = Color32::WHITE;
        self.cfg.module_shape = ModuleShape::Square;
        self.cfg.finder_style = FinderStyle::Square;
        self.cfg.finder_color_enabled = false;
        self.cfg.rounded_radius_ratio = 0.22;
        self.mark_dirty();
    }

    fn apply_preset_soft(&mut self) {
        self.cfg.qr_color = Color32::from_rgb(31, 41, 55);
        self.cfg.bg_color = Color32::from_rgb(248, 250, 252);
        self.cfg.module_shape = ModuleShape::Rounded;
        self.cfg.finder_style = FinderStyle::Rounded;
        self.cfg.finder_color_enabled = true;
        self.cfg.finder_color = Color32::from_rgb(15, 23, 42);
        self.cfg.rounded_radius_ratio = 0.28;
        self.mark_dirty();
    }

    fn apply_preset_modern(&mut self) {
        self.cfg.qr_color = Color32::from_rgb(17, 24, 39);
        self.cfg.bg_color = Color32::from_rgb(255, 255, 255);
        self.cfg.module_shape = ModuleShape::Circle;
        self.cfg.finder_style = FinderStyle::Circle;
        self.cfg.finder_color_enabled = true;
        self.cfg.finder_color = Color32::from_rgb(37, 99, 235);
        self.cfg.rounded_radius_ratio = 0.25;
        self.mark_dirty();
    }

    fn handle_dropped_files(&mut self, ctx: &EguiContext) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());

        for file in dropped {
            if let Some(path) = file.path {
                let ext = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();

                match ext.as_str() {
                    "png" | "jpg" | "jpeg" | "webp" => {
                        self.cfg.logo_path = Some(path.clone());
                        self.status = format!("Drag & drop ile logo yüklendi: {}", path.display());
                        self.mark_dirty();
                    }
                    "json" => {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            if let Ok(project) = serde_json::from_str::<ProjectFile>(&content) {
                                self.cfg = project.into();
                                self.status =
                                    format!("Drag & drop ile proje yüklendi: {}", path.display());
                                self.mark_dirty();
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn top_bar_content(&mut self, ui: &mut Ui, ctx: &EguiContext) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("QR Studio");
            ui.separator();
            ui.label(RichText::new(&self.status).strong());
            ui.separator();

            if ui.button("Classic").clicked() {
                self.apply_preset_classic();
            }
            if ui.button("Soft").clicked() {
                self.apply_preset_soft();
            }
            if ui.button("Modern").clicked() {
                self.apply_preset_modern();
            }

            ui.separator();

            if ui.button("Önizlemeyi Güncelle").clicked() {
                if let Err(e) = self.regenerate_preview(ctx) {
                    self.status = format!("Güncelleme hatası: {e}");
                }
            }

            if ui.button("Kaydet").clicked() {
                if self.dirty {
                    if let Err(e) = self.regenerate_preview(ctx) {
                        self.status = format!("Güncelleme hatası: {e}");
                        return;
                    }
                }
                if let Err(e) = self.save_current() {
                    self.status = format!("Kaydetme hatası: {e}");
                }
            }
        });
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for tab in AppTab::all() {
                let selected = self.active_tab == tab;
                if ui.selectable_label(selected, tab.label()).clicked() {
                    self.active_tab = tab;
                }
            }
        });
        ui.separator();
    }

    fn content_tab(&mut self, ui: &mut Ui) {
        ui.label("QR İçeriği");
        if ui
            .add(
                egui::TextEdit::multiline(&mut self.cfg.data)
                    .desired_rows(6)
                    .hint_text("URL, metin, JSON, token, vCard vb."),
            )
            .changed()
        {
            self.mark_dirty();
        }

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label("Boyut");
            if ui
                .add(DragValue::new(&mut self.cfg.size).range(256..=4096).speed(8))
                .changed()
            {
                self.mark_dirty();
            }
        });

        ui.horizontal(|ui| {
            ui.label("Margin");
            if ui
                .add(DragValue::new(&mut self.cfg.margin).range(0..=20))
                .changed()
            {
                self.mark_dirty();
            }
        });
    }

    fn style_tab(&mut self, ui: &mut Ui) {
        ui.label("QR Rengi");
        if ui.color_edit_button_srgba(&mut self.cfg.qr_color).changed() {
            self.mark_dirty();
        }

        ui.label("Arkaplan Rengi");
        if ui.color_edit_button_srgba(&mut self.cfg.bg_color).changed() {
            self.mark_dirty();
        }

        ui.add_space(8.0);

        ComboBox::from_label("Modül Şekli")
            .selected_text(self.cfg.module_shape.label())
            .show_ui(ui, |ui| {
                for s in ModuleShape::all() {
                    if ui
                        .selectable_value(&mut self.cfg.module_shape, s, s.label())
                        .changed()
                    {
                        self.mark_dirty();
                    }
                }
            });

        if self.cfg.module_shape == ModuleShape::Rounded {
            ui.label("Rounded Radius Ratio");
            if ui
                .add(Slider::new(&mut self.cfg.rounded_radius_ratio, 0.05..=0.50))
                .changed()
            {
                self.mark_dirty();
            }
        }

        let prev_enabled = self.cfg.finder_color_enabled;
        ui.checkbox(&mut self.cfg.finder_color_enabled, "Finder rengi ayrı olsun");
        if self.cfg.finder_color_enabled != prev_enabled {
            self.mark_dirty();
        }

        if self.cfg.finder_color_enabled {
            ui.label("Finder Rengi");
            if ui.color_edit_button_srgba(&mut self.cfg.finder_color).changed() {
                self.mark_dirty();
            }
        }

        ComboBox::from_label("Finder Şekli")
            .selected_text(self.cfg.finder_style.label())
            .show_ui(ui, |ui| {
                for s in FinderStyle::all() {
                    if ui
                        .selectable_value(&mut self.cfg.finder_style, s, s.label())
                        .changed()
                    {
                        self.mark_dirty();
                    }
                }
            });
    }

    fn logo_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Logo Seç").clicked() {
                self.pick_logo();
            }
            if ui.button("Logo Kaldır").clicked() {
                self.clear_logo();
            }
        });

        ui.label("İpucu: Görsel dosyasını pencereye sürükleyip bırakabilirsin.");

        if let Some(path) = &self.cfg.logo_path {
            ui.label(format!("Seçilen logo: {}", path.display()));
        } else {
            ui.label("Seçilen logo yok");
        }

        ui.add_space(8.0);

        if self.cfg.logo_path.is_some() {
            ui.label("Logo Scale");
            if ui
                .add(Slider::new(&mut self.cfg.logo_scale, 0.08..=0.35))
                .changed()
            {
                self.mark_dirty();
            }

            ui.label("Logo Padding");
            if ui
                .add(Slider::new(&mut self.cfg.logo_padding, 0..=100))
                .changed()
            {
                self.mark_dirty();
            }

            ui.label("Logo Kart Rengi");
            if ui.color_edit_button_srgba(&mut self.cfg.logo_bg_color).changed() {
                self.mark_dirty();
            }

            ComboBox::from_label("Logo Şekli")
                .selected_text(self.cfg.logo_shape.label())
                .show_ui(ui, |ui| {
                    for s in LogoShape::all() {
                        if ui
                            .selectable_value(&mut self.cfg.logo_shape, s, s.label())
                            .changed()
                        {
                            self.mark_dirty();
                        }
                    }
                });

            if self.cfg.logo_shape == LogoShape::Rounded {
                ui.label("Logo Card Radius");
                if ui
                    .add(Slider::new(&mut self.cfg.logo_card_radius, 0..=120))
                    .changed()
                {
                    self.mark_dirty();
                }
            }
        }
    }

    fn export_tab(&mut self, ui: &mut Ui) {
        ComboBox::from_label("Çıktı Formatı")
            .selected_text(self.cfg.output_format.label())
            .show_ui(ui, |ui| {
                for f in OutputFormatChoice::all() {
                    if ui
                        .selectable_value(&mut self.cfg.output_format, f, f.label())
                        .changed()
                    {
                        self.mark_dirty();
                    }
                }
            });

        if self.cfg.output_format == OutputFormatChoice::Jpg {
            ui.label("JPEG Kalitesi");
            if ui
                .add(Slider::new(&mut self.cfg.jpeg_quality, 1..=100))
                .changed()
            {
                self.mark_dirty();
            }
        }

        ui.add_space(8.0);
        ui.label("Not:");
        ui.label("- PNG: yaygın ve kaliteli");
        ui.label("- JPG: şeffaflık yok");
        ui.label("- WebP: modern ve küçük boyut");
        ui.label("- SVG: vektörel çıktı");
    }

    fn project_tab(&mut self, ui: &mut Ui, ctx: &EguiContext) {
        if ui.button("Projeyi JSON Olarak Kaydet").clicked() {
            if let Err(e) = self.save_project() {
                self.status = format!("Proje kaydetme hatası: {e}");
            }
        }

        if ui.button("JSON Projesi Aç").clicked() {
            if let Err(e) = self.load_project(ctx) {
                self.status = format!("Proje açma hatası: {e}");
            }
        }

        ui.add_space(8.0);
        ui.label("İpucu: .json proje dosyasını da pencereye sürükleyip bırakabilirsin.");
    }
}

impl App for QrStudioApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut Frame) {
        let ctx = ui.ctx().clone();

        self.handle_dropped_files(&ctx);

        egui::Panel::top("top_bar").show_inside(ui, |ui| {
            self.top_bar_content(ui, &ctx);
        });

        egui::Panel::left("controls")
            .resizable(true)
            .default_size(410.0)
            .show_inside(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    self.tab_bar(ui);

                    match self.active_tab {
                        AppTab::Content => self.content_tab(ui),
                        AppTab::Style => self.style_tab(ui),
                        AppTab::Logo => self.logo_tab(ui),
                        AppTab::Export => self.export_tab(ui),
                        AppTab::Project => self.project_tab(ui, &ctx),
                    }

                    ui.add_space(16.0);

                    if self.dirty {
                        ui.colored_label(Color32::YELLOW, "Değişiklik var. Önizleme güncellenmeli.");
                    }
                });
            });

        CentralPanel::default().show_inside(ui, |ui| {
            if self.dirty {
                if let Err(e) = self.regenerate_preview(&ctx) {
                    self.status = format!("Önizleme hatası: {e}");
                }
            }

            ui.heading("Canlı Önizleme");
            ui.add_space(8.0);

            if let Some(texture) = &self.preview_texture {
                let available = ui.available_size();
                let tex_size = texture.size_vec2();
                let scale = (available.x / tex_size.x).min(available.y / tex_size.y).min(1.0);
                let desired = tex_size * scale.max(0.1);

                ui.vertical_centered(|ui| {
                    ui.image((texture.id(), desired));
                });
            } else {
                ui.label("Henüz önizleme yok");
            }
        });

        let _ = frame;
    }
}

fn render_qr_raster(cfg: &QrRenderConfig) -> Result<DynamicImage> {
    if cfg.data.trim().is_empty() {
        bail!("QR içeriği boş olamaz");
    }

    let code = QrCode::with_error_correction_level(cfg.data.as_bytes(), EcLevel::H)
        .context("QR oluşturulamadı")?;

    let logo_placement = if cfg.logo_path.is_some() {
        Some(calculate_logo_placement(cfg.size, cfg.logo_scale))
    } else {
        None
    };

    let mut base = render_styled_qr(
        &code,
        cfg.size,
        cfg.margin,
        Rgba8::from_color32(cfg.qr_color),
        Rgba8::from_color32(cfg.bg_color),
        cfg.finder_color_enabled
            .then_some(Rgba8::from_color32(cfg.finder_color)),
        cfg.module_shape,
        cfg.finder_style,
        cfg.rounded_radius_ratio,
        logo_placement.as_ref(),
        cfg.logo_padding,
    )?;

    if let (Some(path), Some(lp)) = (&cfg.logo_path, &logo_placement) {
        composite_logo(
            &mut base,
            path,
            lp,
            cfg.logo_padding,
            Rgba8::from_color32(cfg.logo_bg_color),
            cfg.logo_shape,
            cfg.logo_card_radius,
        )?;
    }

    Ok(base)
}

fn render_qr_svg(cfg: &QrRenderConfig) -> Result<String> {
    if cfg.data.trim().is_empty() {
        bail!("QR içeriği boş olamaz");
    }

    let code = QrCode::with_error_correction_level(cfg.data.as_bytes(), EcLevel::H)
        .context("QR oluşturulamadı")?;

    let qr_modules = code.width() as u32;
    let total_modules = qr_modules + cfg.margin * 2;
    let module_size = cfg.size as f32 / total_modules as f32;

    let logo_placement = if cfg.logo_path.is_some() {
        Some(calculate_logo_placement(cfg.size, cfg.logo_scale))
    } else {
        None
    };

    let reserve_rect = logo_placement.as_ref().map(|lp| {
        let extra = cfg.logo_padding as f32;
        (
            lp.x as f32 - extra,
            lp.y as f32 - extra,
            (lp.x + lp.size) as f32 + extra,
            (lp.y + lp.size) as f32 + extra,
        )
    });

    let version = code.version();
    let width = code.width() as i16;

    let bg = Rgba8::from_color32(cfg.bg_color).to_hex_rgb();
    let qr_col = Rgba8::from_color32(cfg.qr_color).to_hex_rgb();
    let finder_col = if cfg.finder_color_enabled {
        Rgba8::from_color32(cfg.finder_color).to_hex_rgb()
    } else {
        qr_col.clone()
    };

    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0}" height="{0}" viewBox="0 0 {0} {0}" shape-rendering="geometricPrecision">"#,
        cfg.size
    ));
    svg.push_str(&format!(
        r#"<rect x="0" y="0" width="{0}" height="{0}" fill="{1}" />"#,
        cfg.size, bg
    ));

    for my in 0..total_modules {
        for mx in 0..total_modules {
            let qx = mx as i32 - cfg.margin as i32;
            let qy = my as i32 - cfg.margin as i32;

            let in_matrix = qx >= 0 && qy >= 0 && qx < qr_modules as i32 && qy < qr_modules as i32;
            if !in_matrix {
                continue;
            }

            let is_dark = code[(qx as usize, qy as usize)] != QrColor::Light;
            if !is_dark {
                continue;
            }

            let x = mx as f32 * module_size;
            let y = my as f32 * module_size;
            let w = module_size;
            let h = module_size;

            let is_functional = canvas::is_functional(version, width, qx as i16, qy as i16);

            if let Some((rx1, ry1, rx2, ry2)) = reserve_rect {
                let cx = x + w / 2.0;
                let cy = y + h / 2.0;
                let overlaps = cx >= rx1 && cx <= rx2 && cy >= ry1 && cy <= ry2;
                if overlaps && !is_functional {
                    continue;
                }
            }

            let in_finder = is_in_finder_region(qx as u32, qy as u32, qr_modules);

            let fill = if in_finder { &finder_col } else { &qr_col };

            let shape = if in_finder {
                match cfg.finder_style {
                    FinderStyle::MatchQr => cfg.module_shape,
                    FinderStyle::Square => ModuleShape::Square,
                    FinderStyle::Rounded => ModuleShape::Rounded,
                    FinderStyle::Circle => ModuleShape::Circle,
                }
            } else {
                cfg.module_shape
            };

            svg.push_str(&svg_module(
                x,
                y,
                w,
                h,
                fill,
                shape,
                cfg.rounded_radius_ratio,
            ));
        }
    }

    if let (Some(lp), Some(logo_path)) = (&logo_placement, &cfg.logo_path) {
        let card_x = lp.x.saturating_sub(cfg.logo_padding) as f32;
        let card_y = lp.y.saturating_sub(cfg.logo_padding) as f32;
        let card_size = (lp.size + cfg.logo_padding * 2) as f32;
        let logo_fill = Rgba8::from_color32(cfg.logo_bg_color).to_hex_rgb();

        svg.push_str(&svg_logo_card(
            card_x,
            card_y,
            card_size,
            card_size,
            &logo_fill,
            cfg.logo_shape,
            cfg.logo_card_radius as f32,
        ));

        if let Ok(logo_bytes) = std::fs::read(logo_path) {
            let mime = match logo_path
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "jpg" | "jpeg" => "image/jpeg",
                "webp" => "image/webp",
                _ => "image/png",
            };

            let encoded = base64::engine::general_purpose::STANDARD.encode(logo_bytes);
            let href = format!("data:{};base64,{}", mime, encoded);

            let clip_id = "logoClip";
            svg.push_str(&svg_logo_clip(
                clip_id,
                lp.x as f32,
                lp.y as f32,
                lp.size as f32,
                lp.size as f32,
                cfg.logo_shape,
                cfg.logo_card_radius as f32,
            ));

            svg.push_str(&format!(
                r#"<image x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" href="{}" clip-path="url(#{})" preserveAspectRatio="xMidYMid slice" />"#,
                lp.x as f32,
                lp.y as f32,
                lp.size as f32,
                lp.size as f32,
                href,
                clip_id
            ));
        }
    }

    svg.push_str("</svg>");
    Ok(svg)
}

fn svg_module(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: &str,
    shape: ModuleShape,
    rounded_radius_ratio: f32,
) -> String {
    match shape {
        ModuleShape::Square => format!(
            r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" fill="{}" />"#,
            x, y, w, h, fill
        ),
        ModuleShape::Rounded => {
            let r = (w.min(h) * rounded_radius_ratio).max(1.0);
            format!(
                r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" rx="{:.3}" ry="{:.3}" fill="{}" />"#,
                x, y, w, h, r, r, fill
            )
        }
        ModuleShape::Circle => format!(
            r#"<circle cx="{:.3}" cy="{:.3}" r="{:.3}" fill="{}" />"#,
            x + w / 2.0,
            y + h / 2.0,
            w.min(h) / 2.0,
            fill
        ),
    }
}

fn svg_logo_card(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: &str,
    shape: LogoShape,
    radius: f32,
) -> String {
    match shape {
        LogoShape::Square => format!(
            r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" fill="{}" />"#,
            x, y, w, h, fill
        ),
        LogoShape::Rounded => {
            let r = radius.min(w / 2.0).min(h / 2.0);
            format!(
                r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" rx="{:.3}" ry="{:.3}" fill="{}" />"#,
                x, y, w, h, r, r, fill
            )
        }
        LogoShape::Circle => format!(
            r#"<circle cx="{:.3}" cy="{:.3}" r="{:.3}" fill="{}" />"#,
            x + w / 2.0,
            y + h / 2.0,
            w.min(h) / 2.0,
            fill
        ),
    }
}

fn svg_logo_clip(
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    shape: LogoShape,
    radius: f32,
) -> String {
    match shape {
        LogoShape::Square => format!(
            r#"<defs><clipPath id="{}"><rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" /></clipPath></defs>"#,
            id, x, y, w, h
        ),
        LogoShape::Rounded => {
            let r = radius.min(w / 2.0).min(h / 2.0);
            format!(
                r#"<defs><clipPath id="{}"><rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" rx="{:.3}" ry="{:.3}" /></clipPath></defs>"#,
                id, x, y, w, h, r, r
            )
        }
        LogoShape::Circle => format!(
            r#"<defs><clipPath id="{}"><circle cx="{:.3}" cy="{:.3}" r="{:.3}" /></clipPath></defs>"#,
            id,
            x + w / 2.0,
            y + h / 2.0,
            w.min(h) / 2.0
        ),
    }
}

fn dynamic_image_to_texture(
    ctx: &EguiContext,
    name: &str,
    img: &DynamicImage,
) -> Result<TextureHandle> {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Ok(ctx.load_texture(name.to_owned(), color_image, TextureOptions::LINEAR))
}

fn ensure_extension(mut path: PathBuf, ext: &str) -> PathBuf {
    let has_ext = path
        .extension()
        .and_then(|x| x.to_str())
        .map(|x| x.eq_ignore_ascii_case(ext))
        .unwrap_or(false);

    if !has_ext {
        path.set_extension(ext);
    }

    path
}

fn calculate_logo_placement(canvas_size: u32, logo_scale: f32) -> LogoPlacement {
    let size = ((canvas_size as f32) * logo_scale).round() as u32;
    let x = (canvas_size - size) / 2;
    let y = (canvas_size - size) / 2;
    LogoPlacement { x, y, size }
}

fn render_styled_qr(
    code: &QrCode,
    canvas_size: u32,
    margin_modules: u32,
    qr_color: Rgba8,
    bg_color: Rgba8,
    finder_color: Option<Rgba8>,
    module_shape: ModuleShape,
    finder_style: FinderStyle,
    rounded_radius_ratio: f32,
    logo_placement: Option<&LogoPlacement>,
    logo_padding: u32,
) -> Result<DynamicImage> {
    let mut pixmap = Pixmap::new(canvas_size, canvas_size)
        .ok_or_else(|| anyhow!("Pixmap oluşturulamadı"))?;

    pixmap.fill(bg_color.to_skia());

    let qr_modules = code.width() as u32;
    let total_modules = qr_modules + margin_modules * 2;
    let module_size = canvas_size as f32 / total_modules as f32;

    let reserve_rect = logo_placement.map(|lp| {
        let extra = logo_padding as f32;
        (
            lp.x as f32 - extra,
            lp.y as f32 - extra,
            (lp.x + lp.size) as f32 + extra,
            (lp.y + lp.size) as f32 + extra,
        )
    });

    let version = code.version();
    let width = code.width() as i16;

    for my in 0..total_modules {
        for mx in 0..total_modules {
            let qx = mx as i32 - margin_modules as i32;
            let qy = my as i32 - margin_modules as i32;

            let in_matrix = qx >= 0 && qy >= 0 && qx < qr_modules as i32 && qy < qr_modules as i32;
            if !in_matrix {
                continue;
            }

            let is_dark = code[(qx as usize, qy as usize)] != QrColor::Light;
            if !is_dark {
                continue;
            }

            let x = mx as f32 * module_size;
            let y = my as f32 * module_size;
            let w = module_size;
            let h = module_size;

            let is_functional = canvas::is_functional(version, width, qx as i16, qy as i16);

            if let Some((rx1, ry1, rx2, ry2)) = reserve_rect {
                let cx = x + w / 2.0;
                let cy = y + h / 2.0;
                let overlaps = cx >= rx1 && cx <= rx2 && cy >= ry1 && cy <= ry2;
                if overlaps && !is_functional {
                    continue;
                }
            }

            let in_finder = is_in_finder_region(qx as u32, qy as u32, qr_modules);

            let color = if in_finder {
                finder_color.unwrap_or(qr_color)
            } else {
                qr_color
            };

            let shape = if in_finder {
                match finder_style {
                    FinderStyle::MatchQr => module_shape,
                    FinderStyle::Square => ModuleShape::Square,
                    FinderStyle::Rounded => ModuleShape::Rounded,
                    FinderStyle::Circle => ModuleShape::Circle,
                }
            } else {
                module_shape
            };

            let mut paint = Paint::default();
            paint.set_color(color.to_skia());
            paint.anti_alias = true;

            draw_module(
                pixmap.as_mut(),
                x,
                y,
                w,
                h,
                &paint,
                shape,
                rounded_radius_ratio,
            )?;
        }
    }

    let png_bytes = pixmap.encode_png().context("Pixmap PNG encode hatası")?;
    let image = image::load_from_memory(&png_bytes).context("Pixmap image'e çevrilemedi")?;
    Ok(image)
}

fn is_in_finder_region(x: u32, y: u32, width: u32) -> bool {
    let top_left = x <= 7 && y <= 7;
    let top_right = x >= width.saturating_sub(8) && y <= 7;
    let bottom_left = x <= 7 && y >= width.saturating_sub(8);
    top_left || top_right || bottom_left
}

fn draw_module(
    mut canvas: tiny_skia::PixmapMut<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    paint: &Paint<'_>,
    shape: ModuleShape,
    rounded_radius_ratio: f32,
) -> Result<()> {
    match shape {
        ModuleShape::Square => {
            let rect = Rect::from_xywh(x, y, w, h).ok_or_else(|| anyhow!("Geçersiz rect"))?;
            canvas.fill_rect(rect, paint, Transform::identity(), None);
        }
        ModuleShape::Circle => {
            let radius = w.min(h) * 0.5;
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            let path = PathBuilder::from_circle(cx, cy, radius)
                .ok_or_else(|| anyhow!("Circle path oluşturulamadı"))?;
            canvas.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
        }
        ModuleShape::Rounded => {
            let radius = (w.min(h) * rounded_radius_ratio).max(1.0);
            let path = rounded_rect_path(x, y, w, h, radius)?;
            canvas.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    Ok(())
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Result<SkPath> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let k = 0.552_284_8_f32;

    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + r * k, y, x + w, y + r - r * k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(
        x + w,
        y + h - r + r * k,
        x + w - r + r * k,
        y + h,
        x + w - r,
        y + h,
    );
    pb.line_to(x + r, y + h);
    pb.cubic_to(
        x + r - r * k,
        y + h,
        x,
        y + h - r + r * k,
        x,
        y + h - r,
    );
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - r * k, x + r - r * k, y, x + r, y);
    pb.close();

    pb.finish()
        .ok_or_else(|| anyhow!("Rounded path oluşturulamadı"))
}

fn composite_logo(
    base: &mut DynamicImage,
    logo_path: &Path,
    placement: &LogoPlacement,
    logo_padding: u32,
    logo_bg_color: Rgba8,
    logo_shape: LogoShape,
    logo_card_radius: u32,
) -> Result<()> {
    let logo = image::open(logo_path)
        .with_context(|| format!("Logo açılamadı: {}", logo_path.display()))?;

    let padded_size = placement.size + logo_padding * 2;
    let mut card = RgbaImage::from_pixel(padded_size, padded_size, Rgba([0, 0, 0, 0]));

    draw_logo_card(
        &mut card,
        logo_bg_color.to_img(),
        logo_shape,
        logo_card_radius,
    );

    let inner_logo = fit_image_to_square(&logo, placement.size);
    let inner_logo = apply_logo_mask(inner_logo, logo_shape, logo_card_radius);

    overlay(
        &mut card,
        &inner_logo,
        i64::from(logo_padding),
        i64::from(logo_padding),
    );

    let card_x = placement.x.saturating_sub(logo_padding);
    let card_y = placement.y.saturating_sub(logo_padding);

    overlay(base, &DynamicImage::ImageRgba8(card), card_x.into(), card_y.into());
    Ok(())
}

fn fit_image_to_square(img: &DynamicImage, size: u32) -> DynamicImage {
    img.resize_to_fill(size, size, FilterType::Lanczos3)
}

fn apply_logo_mask(img: DynamicImage, shape: LogoShape, radius: u32) -> DynamicImage {
    let mut rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();

    match shape {
        LogoShape::Square => {}
        LogoShape::Circle => {
            let cx = w as f32 / 2.0;
            let cy = h as f32 / 2.0;
            let r = (w.min(h) as f32) / 2.0;
            for y in 0..h {
                for x in 0..w {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    if (dx * dx + dy * dy).sqrt() > r {
                        let p = rgba.get_pixel_mut(x, y);
                        *p = Rgba([p[0], p[1], p[2], 0]);
                    }
                }
            }
        }
        LogoShape::Rounded => {
            let rr = radius.min(w / 2).min(h / 2) as f32;
            for y in 0..h {
                for x in 0..w {
                    if !point_in_rounded_rect(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        w as f32,
                        h as f32,
                        rr,
                    ) {
                        let p = rgba.get_pixel_mut(x, y);
                        *p = Rgba([p[0], p[1], p[2], 0]);
                    }
                }
            }
        }
    }

    DynamicImage::ImageRgba8(rgba)
}

fn draw_logo_card(canvas: &mut RgbaImage, color: Rgba<u8>, shape: LogoShape, radius: u32) {
    let (w, h) = canvas.dimensions();

    match shape {
        LogoShape::Square => {
            for y in 0..h {
                for x in 0..w {
                    canvas.put_pixel(x, y, color);
                }
            }
        }
        LogoShape::Circle => {
            let cx = w as f32 / 2.0;
            let cy = h as f32 / 2.0;
            let r = (w.min(h) as f32) / 2.0;
            for y in 0..h {
                for x in 0..w {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    if (dx * dx + dy * dy).sqrt() <= r {
                        canvas.put_pixel(x, y, color);
                    }
                }
            }
        }
        LogoShape::Rounded => {
            let rr = radius.min(w / 2).min(h / 2) as f32;
            for y in 0..h {
                for x in 0..w {
                    if point_in_rounded_rect(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        w as f32,
                        h as f32,
                        rr,
                    ) {
                        canvas.put_pixel(x, y, color);
                    }
                }
            }
        }
    }
}

fn point_in_rounded_rect(px: f32, py: f32, w: f32, h: f32, r: f32) -> bool {
    if px >= r && px <= (w - r) {
        return py >= 0.0 && py <= h;
    }
    if py >= r && py <= (h - r) {
        return px >= 0.0 && px <= w;
    }

    let corners = [(r, r), (w - r, r), (r, h - r), (w - r, h - r)];
    corners.iter().any(|(cx, cy)| {
        let dx = px - cx;
        let dy = py - cy;
        dx * dx + dy * dy <= r * r
    })
}

fn save_raster_image(
    img: &DynamicImage,
    output: &Path,
    format: OutputFormatChoice,
    jpeg_quality: u8,
) -> Result<()> {
    match format {
        OutputFormatChoice::Png => {
            img.save_with_format(output, ImageFormat::Png)
                .with_context(|| format!("PNG kaydedilemedi: {}", output.display()))?;
        }
        OutputFormatChoice::Jpg => {
            let rgb = img.to_rgb8();
            let file = File::create(output)
                .with_context(|| format!("Dosya oluşturulamadı: {}", output.display()))?;
            let writer = BufWriter::new(file);
            let mut encoder = JpegEncoder::new_with_quality(writer, jpeg_quality);
            encoder
                .encode_image(&DynamicImage::ImageRgb8(rgb))
                .with_context(|| format!("JPG kaydedilemedi: {}", output.display()))?;
        }
        OutputFormatChoice::Webp => {
            let rgba = img.to_rgba8();
            let file = File::create(output)
                .with_context(|| format!("Dosya oluşturulamadı: {}", output.display()))?;
            let writer = BufWriter::new(file);
            let encoder = WebPEncoder::new_lossless(writer);
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .with_context(|| format!("WebP kaydedilemedi: {}", output.display()))?;
        }
        OutputFormatChoice::Svg => bail!("SVG için save_current içindeki SVG yolu kullanılmalı"),
    }

    Ok(())
}