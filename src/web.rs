//! LAN HTTP server：同網段瀏覽器開 `http://tdisplay.local/`。

use core::fmt::Write as _;

use embassy_executor::Spawner;
use embassy_net::{Ipv4Address, Stack};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};
use heapless::String;
use log::info;
use picoserve::{
    response::{Content, Redirect, StatusCode},
    routing::{get, post},
};
use static_cell::StaticCell;

use crate::buttons;
use crate::mdns;
use crate::weather::Weather;

const WEB_TASK_POOL_SIZE: usize = 2;
pub const HTTP_PORT: u16 = 80;
const HTML_CAP: usize = 1536;

struct Snapshot {
    ip: Option<Ipv4Address>,
    weather: Option<Weather>,
    error: Option<String<48>>,
}

impl Snapshot {
    const fn new() -> Self {
        Self {
            ip: None,
            weather: None,
            error: None,
        }
    }
}

static SNAPSHOT: Mutex<CriticalSectionRawMutex, Snapshot> = Mutex::new(Snapshot::new());

struct WebBuffers {
    tcp_rx: [u8; 1024],
    tcp_tx: [u8; 1024],
    http: [u8; 2048],
}

static WORKERS: [StaticCell<WebBuffers>; WEB_TASK_POOL_SIZE] =
    [const { StaticCell::new() }; WEB_TASK_POOL_SIZE];

static CONFIG: picoserve::Config = picoserve::Config::const_default();

struct HtmlPage(String<HTML_CAP>);

impl Content for HtmlPage {
    fn content_type(&self) -> &'static str {
        "text/html; charset=utf-8"
    }

    fn content_length(&self) -> usize {
        self.0.len()
    }

    async fn write_content<W: picoserve::io::Write>(self, mut writer: W) -> Result<(), W::Error> {
        writer.write_all(self.0.as_bytes()).await
    }
}

/// 把目前 IP / 天氣寫給網頁 handlers 讀。
pub async fn publish(
    ip: Option<Ipv4Address>,
    weather: Option<&Weather>,
    error: Option<&String<48>>,
) {
    let mut snap = SNAPSHOT.lock().await;
    snap.ip = ip;
    snap.weather = weather.cloned();
    snap.error = error.cloned();
}

pub fn start(spawner: &Spawner, stack: Stack<'static>) {
    for task_id in 0..WEB_TASK_POOL_SIZE {
        spawner.spawn(web_task(task_id, stack).unwrap());
    }
}

#[embassy_executor::task(pool_size = WEB_TASK_POOL_SIZE)]
async fn web_task(task_id: usize, stack: Stack<'static>) -> ! {
    let buffers = WORKERS[task_id].uninit().write(WebBuffers {
        tcp_rx: [0; 1024],
        tcp_tx: [0; 1024],
        http: [0; 2048],
    });

    let app = picoserve::Router::new()
        .route("/", get(async || index().await))
        .route("/refresh", post(async || refresh().await))
        .route("/favicon.ico", get(async || StatusCode::NO_CONTENT));

    info!("web task {task_id} listening on :{HTTP_PORT}");

    picoserve::Server::new(&app, &CONFIG, &mut buffers.http)
        .listen_and_serve(
            task_id,
            stack,
            HTTP_PORT,
            &mut buffers.tcp_rx,
            &mut buffers.tcp_tx,
        )
        .await
        .into_never()
}

async fn index() -> HtmlPage {
    let snap = SNAPSHOT.lock().await;
    let ip = snap.ip;
    let weather = snap.weather.clone();
    let error = snap.error.clone();
    drop(snap);
    render(ip, weather.as_ref(), error.as_ref())
}

async fn refresh() -> Redirect {
    let _ = buttons::EVENTS.try_send(buttons::Event::Refresh);
    info!("website requested weather refresh");
    Redirect::to("/")
}

fn render(
    ip: Option<Ipv4Address>,
    weather: Option<&Weather>,
    error: Option<&String<48>>,
) -> HtmlPage {
    let mut html = String::new();
    let _ = html.push_str(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>T-Display</title><style>\
         body{font-family:sans-serif;background:#111;color:#eee;margin:2rem;max-width:28rem}\
         h1{color:#fc0} .meta{color:#9aa} .err{color:#f66} button{font-size:1.1rem;padding:.5rem 1rem}\
         </style></head><body><h1>Hello from T-Display</h1>",
    );

    let mut site = String::<48>::new();
    mdns::write_site_url(&mut site, HTTP_PORT);
    let _ = write!(html, "<p class=\"meta\">{site}</p>");
    match ip {
        Some(addr) if HTTP_PORT == 80 => {
            let _ = write!(html, "<p class=\"meta\">http://{addr}/</p>");
        }
        Some(addr) => {
            let _ = write!(html, "<p class=\"meta\">http://{addr}:{HTTP_PORT}/</p>");
        }
        None => {
            let _ = html.push_str("<p class=\"meta\">waiting for IP</p>");
        }
    }

    match weather {
        Some(wx) => {
            let _ = html.push_str("<p>");
            push_escaped(&mut html, wx.place.as_str());
            let _ = html.push_str("</p><p>");
            push_escaped(&mut html, wx.temp_c.as_str());
            let _ = html.push_str("</p><p>");
            push_escaped(&mut html, wx.condition.as_str());
            let _ = html.push_str("</p>");
        }
        None => match error {
            Some(err) => {
                let _ = html.push_str("<p class=\"err\">");
                push_escaped(&mut html, err.as_str());
                let _ = html.push_str("</p>");
            }
            None => {
                let _ = html.push_str("<p class=\"meta\">no weather data</p>");
            }
        },
    }

    let _ = html.push_str(
        "<form method=\"post\" action=\"/refresh\"><button>Refresh</button></form>\
         </body></html>",
    );

    HtmlPage(html)
}

fn push_escaped(out: &mut String<HTML_CAP>, text: &str) {
    for ch in text.chars() {
        let _ = match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        };
    }
}
