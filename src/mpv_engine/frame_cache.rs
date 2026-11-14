// FrameCache — offscreen FBO u koji mpv renderuje, pa se kopira (blit) u GLArea.
//
// Zašto: tokom animacije sidebar-a (ili resize-a prozora) GLArea menja veličinu
// na svakom frame-u. Kad mpv renderuje direktno u GLArea, svaki frame animacije
// znači kompletan mpv render na novoj veličini (HDR tone mapping, lanczos scaler,
// realokacija mpv-ovih internih FBO-a, libass ponovo rasterizuje titl) — sinhrono
// na GTK main thread-u. Kod 4K HDR materijala to ne stane u frame budžet → seckanje.
//
// Sa kešom: dok se veličina menja, mpv renderuje SAMO kad stigne novi video frame
// i to na poslednjoj "smirenoj" veličini; GLArea na svakom frame-u animacije samo
// skalira keširan kadar (jedan glBlitFramebuffer, praktično besplatno). Kad se
// veličina smiri, mpv jednom renderuje na novoj veličini → oštra slika.
// (Isti princip kao Tsukimi: mpv render odvojen od GTK frame-a, GTK samo skalira teksturu.)

use gl::types::{GLint, GLuint};

/// Pravougaonik u pikselima framebuffer-a (x, y, w, h).
type Rect = (i32, i32, i32, i32);

#[derive(Debug, Default)]
pub struct FrameCache {
    fbo: GLuint,
    tex: GLuint,
    /// Veličina keša (= veličina na kojoj je mpv poslednji put renderovao).
    pub width: i32,
    pub height: i32,
    /// Keš sadrži važeći kadar.
    pub valid: bool,
    /// Display aspect videa (dw/dh) u trenutku rendera — da bi se tokom skaliranja
    /// isekao samo video (bez crnih traka) i smestio u novu veličinu tačno kao što bi
    /// mpv to uradio. None → skalira se ceo keš.
    pub video_aspect: Option<f64>,
}

impl FrameCache {
    pub fn fbo(&self) -> GLuint {
        self.fbo
    }

    /// Obezbeđuje FBO + teksturu tačne veličine (poziva se sa aktivnim GL kontekstom).
    pub fn ensure_size(&mut self, w: i32, h: i32) {
        unsafe {
            if self.fbo == 0 {
                gl::GenFramebuffers(1, &mut self.fbo);
                gl::GenTextures(1, &mut self.tex);
                self.width = 0;
                self.height = 0;
            }
            if self.width == w && self.height == h {
                return;
            }
            let mut prev_tex: GLint = 0;
            gl::GetIntegerv(gl::TEXTURE_BINDING_2D, &mut prev_tex);
            let mut prev_fbo: GLint = 0;
            gl::GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut prev_fbo);

            gl::BindTexture(gl::TEXTURE_2D, self.tex);
            gl::TexImage2D(
                gl::TEXTURE_2D,
                0,
                gl::RGBA8 as GLint,
                w,
                h,
                0,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                std::ptr::null(),
            );
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as GLint);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as GLint);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as GLint);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as GLint);

            gl::BindFramebuffer(gl::FRAMEBUFFER, self.fbo);
            gl::FramebufferTexture2D(
                gl::FRAMEBUFFER,
                gl::COLOR_ATTACHMENT0,
                gl::TEXTURE_2D,
                self.tex,
                0,
            );

            gl::BindTexture(gl::TEXTURE_2D, prev_tex as GLuint);
            gl::BindFramebuffer(gl::FRAMEBUFFER, prev_fbo as GLuint);

            self.width = w;
            self.height = h;
            self.valid = false;
        }
    }

    /// Kopira keš u `dst_fbo` veličine (dst_w, dst_h): crna pozadina + video skaliran
    /// sa očuvanim odnosom stranica (isti raspored kao mpv-ov keepaspect, centrirano).
    pub fn blit_to(&self, dst_fbo: GLuint, dst_w: i32, dst_h: i32) {
        unsafe {
            gl::Disable(gl::SCISSOR_TEST);
            gl::BindFramebuffer(gl::FRAMEBUFFER, dst_fbo);
            gl::ClearColor(0.0, 0.0, 0.0, 1.0);
            gl::Clear(gl::COLOR_BUFFER_BIT);
            if !self.valid || self.width <= 0 || self.height <= 0 {
                return;
            }

            let (src, dst) = if self.width == dst_w && self.height == dst_h {
                let r = (0, 0, dst_w, dst_h);
                (r, r)
            } else {
                // Izvor: deo keša koji zauzima video (bez letterbox/pillarbox traka).
                let aspect = self
                    .video_aspect
                    .unwrap_or(self.width as f64 / self.height as f64);
                let src = fit_rect(aspect, self.width, self.height);
                (src, fit_rect(aspect, dst_w, dst_h))
            };

            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, self.fbo);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, dst_fbo);
            gl::BlitFramebuffer(
                src.0,
                src.1,
                src.0 + src.2,
                src.1 + src.3,
                dst.0,
                dst.1,
                dst.0 + dst.2,
                dst.1 + dst.3,
                gl::COLOR_BUFFER_BIT,
                gl::LINEAR,
            );
            gl::BindFramebuffer(gl::FRAMEBUFFER, dst_fbo);
        }
    }
}

/// Najveći pravougaonik zadatog odnosa stranica centriran u (w, h).
fn fit_rect(aspect: f64, w: i32, h: i32) -> Rect {
    if aspect <= 0.0 || !aspect.is_finite() {
        return (0, 0, w, h);
    }
    let (fw, fh) = (w as f64, h as f64);
    let (rw, rh) = if fw / fh > aspect {
        (fh * aspect, fh)
    } else {
        (fw, fw / aspect)
    };
    let (rw, rh) = (rw.round() as i32, rh.round() as i32);
    ((w - rw) / 2, (h - rh) / 2, rw.max(1), rh.max(1))
}
