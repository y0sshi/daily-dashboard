//! 朝ダッシュボードのサーバー。`Server::bind` → `serve` で起動する。

mod advice;
mod chart;
mod config;
mod garbage;
mod roads;
mod route_search;
mod server;
mod state;
mod time;
mod trains;
mod view;
mod weather;

pub use server::{Server, ServerOptions};

/// 設定ファイルの例（初回起動時の雛形に使う）
pub const EXAMPLE_CONFIG: &str = include_str!("../config.example.toml");
