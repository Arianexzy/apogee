use std::env;

pub fn password() -> String {
  env::var("PASSWORD").expect("PASSWORD not set in .env")
}