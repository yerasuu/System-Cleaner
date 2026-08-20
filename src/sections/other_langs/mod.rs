mod crystal;
mod dart;
mod deno;
mod dlang;
mod dotnet;
mod nim;
mod ocaml;
mod perl;
mod ruby;

use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    nim::run(ctx);
    dlang::run(ctx);
    ocaml::run(ctx);
    crystal::run(ctx);
    deno::run(ctx);
    ruby::run(ctx);
    dart::run(ctx);
    perl::run(ctx);
    dotnet::run(ctx);
}
