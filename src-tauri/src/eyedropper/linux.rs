use super::{Frame, Monitor};
use ashpd::desktop::{screenshot::Screenshot, Color, ResponseError};
use x11rb::{
    connection::Connection,
    image::{Image, PixelLayout},
    protocol::xproto::ConnectionExt,
    rust_connection::RustConnection,
};

pub(super) async fn portal_pick() -> Result<Option<[f64; 3]>, String> {
    // Wayland delegates the gesture and pixel access to the compositor.
    let request = Color::pick().send().await;
    match request.and_then(|request| request.response()) {
        Ok(color) => Ok(Some([color.red(), color.green(), color.blue()])),
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) struct Reader {
    conn: RustConnection,
    root: u32,
    layout: PixelLayout,
}

impl Reader {
    pub(super) fn open() -> Result<Self, String> {
        if crate::midi_input::is_wayland() {
            return Err("Use the desktop portal on Wayland".into());
        }
        let (conn, index) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let compositor = conn
            .intern_atom(true, format!("_NET_WM_CM_S{index}").as_bytes())
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?
            .atom;
        if compositor == 0
            || conn
                .get_selection_owner(compositor)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?
                .owner
                == 0
        {
            return Err("X11 transparency needs a compositor".into());
        }
        let screen = &conn.setup().roots[index];
        let root = screen.root;
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == screen.root_visual)
            .ok_or("Unknown X11 visual")?;
        let layout = PixelLayout::from_visual_type(*visual).map_err(|e| e.to_string())?;
        Ok(Self { conn, root, layout })
    }

    pub(super) fn pixel(&self, x: i32, y: i32) -> Result<[u8; 3], String> {
        let x = i16::try_from(x).map_err(|e| e.to_string())?;
        let y = i16::try_from(y).map_err(|e| e.to_string())?;
        let (image, _) =
            Image::get(&self.conn, self.root, x, y, 1, 1).map_err(|e| e.to_string())?;
        let (r, g, b) = self.layout.decode(image.get_pixel(0, 0));
        Ok([(r >> 8) as u8, (g >> 8) as u8, (b >> 8) as u8])
    }
}

pub(super) async fn capture(monitors: &[Monitor]) -> Result<Option<Vec<Frame>>, String> {
    if crate::midi_input::is_wayland() {
        return portal_capture(monitors).await;
    }
    let (conn, index) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let screen = &conn.setup().roots[index];
    let mut frames = Vec::new();
    for monitor in monitors {
        let position = monitor.position();
        let size = monitor.size();
        let width = u16::try_from(size.width).map_err(|e| e.to_string())?;
        let height = u16::try_from(size.height).map_err(|e| e.to_string())?;
        let (image, id) = Image::get(
            &conn,
            screen.root,
            position
                .x
                .try_into()
                .map_err(|_| "Invalid display origin")?,
            position
                .y
                .try_into()
                .map_err(|_| "Invalid display origin")?,
            width,
            height,
        )
        .map_err(|e| e.to_string())?;
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|visual| visual.visual_id == id)
            .ok_or("Unknown X11 visual")?;
        let layout = PixelLayout::from_visual_type(*visual).map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
        for y in 0..height {
            for x in 0..width {
                let (r, g, b) = layout.decode(image.get_pixel(x, y));
                bytes.extend_from_slice(&[(b >> 8) as u8, (g >> 8) as u8, (r >> 8) as u8, 255]);
            }
        }
        frames.push(Frame {
            bytes,
            raw_width: size.width,
            crop: None,
        });
    }
    Ok(Some(frames))
}

async fn portal_capture(monitors: &[Monitor]) -> Result<Option<Vec<Frame>>, String> {
    // Wayland owns consent and supplies one desktop image. Do not query XWayland,
    // request remote control, or delete a file owned by the desktop portal.
    let request = Screenshot::request()
        .interactive(false)
        .modal(true)
        .send()
        .await;
    let screenshot = match request.and_then(|request| request.response()) {
        Ok(screenshot) => screenshot,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let path = url::Url::parse(screenshot.uri().as_str())
        .ok()
        .and_then(|url| url.to_file_path().ok())
        .ok_or("Invalid portal screenshot URI")?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bounds: Vec<_> = monitors
        .iter()
        .map(|monitor| {
            let pos = monitor.position().to_logical::<f64>(monitor.scale_factor());
            let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
            (pos.x, pos.y, size.width, size.height)
        })
        .collect();
    let left = bounds.iter().map(|b| b.0).fold(f64::INFINITY, f64::min);
    let top = bounds.iter().map(|b| b.1).fold(f64::INFINITY, f64::min);
    let width = bounds
        .iter()
        .map(|b| b.0 + b.2)
        .fold(f64::NEG_INFINITY, f64::max)
        - left;
    let height = bounds
        .iter()
        .map(|b| b.1 + b.3)
        .fold(f64::NEG_INFINITY, f64::max)
        - top;
    Ok(Some(
        bounds
            .into_iter()
            .map(|(x, y, w, h)| Frame {
                bytes: bytes.clone(),
                raw_width: 0,
                crop: Some([
                    (x - left) / width,
                    (y - top) / height,
                    w / width,
                    h / height,
                ]),
            })
            .collect(),
    ))
}
