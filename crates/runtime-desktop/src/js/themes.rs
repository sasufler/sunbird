//! `phoenix.themes` on desktop: `.theme.css` themes through
//! [`crate::gpui_theme`], with the method names Android's themes use.

use rquickjs::{
   Array,
   Ctx,
   Exception,
   Function,
   Object,
};

use crate::{
   gpui_theme,
   looks::{
      self,
      Owner,
   },
   mana_theme,
};

pub fn object<'js>(ctx: &Ctx<'js>, plugin: &str) -> rquickjs::Result<Object<'js>> {
   let themes = Object::new(ctx.clone())?;
   themes.set(
      "supported",
      Function::new(ctx.clone(), gpui_theme::is_supported)?,
   )?;
   attach_list_and_stack(ctx, &themes)?;
   attach_css_and_install(ctx, &themes, plugin)?;
   attach_reload(ctx, &themes, plugin)?;
   Ok(themes)
}

fn attach_list_and_stack<'js>(ctx: &Ctx<'js>, themes: &Object<'js>) -> rquickjs::Result<()> {
   themes.set(
      "list",
      Function::new(
         ctx.clone(),
         |ctx: Ctx<'js>| -> rquickjs::Result<Array<'js>> {
            let active = looks::active_file();
            let arr = Array::new(ctx.clone())?;
            for (i, theme) in gpui_theme::list(&looks::themes_dir()).into_iter().enumerate() {
               let enabled = mana_theme::is_enabled(&theme.file);
               let item = Object::new(ctx.clone())?;
               item.set(
                  "active",
                  active.as_deref() == Some(theme.file.as_str()) || enabled,
               )?;
               item.set("enabled", enabled)?;
               item.set("id", theme.file)?;
               item.set("name", theme.name)?;
               if let Some(description) = theme.description {
                  item.set("description", description)?;
               }
               if let Some(version) = theme.version {
                  item.set("version", version)?;
               }
               if let Some(source) = theme.source {
                  item.set("source", source)?;
               }
               let authors = Array::new(ctx.clone())?;
               if let Some(author) = theme.author {
                  authors.set(0, author)?;
               }
               item.set("authors", authors)?;
               arr.set(i, item)?;
            }
            Ok(arr)
         },
      )?,
   )?;
   themes.set(
      "enabled",
      Function::new(
         ctx.clone(),
         |ctx: Ctx<'js>| -> rquickjs::Result<Array<'js>> {
            let arr = Array::new(ctx.clone())?;
            for (i, file) in mana_theme::enabled_files().into_iter().enumerate() {
               arr.set(i, file)?;
            }
            Ok(arr)
         },
      )?,
   )?;
   themes.set(
      "setEnabled",
      Function::new(ctx.clone(), |ctx: Ctx<'js>, id: String, on: bool| {
         if !mana_theme::is_supported() {
            return Err(Exception::throw_message(
               &ctx,
               "themes are not supported on this build",
            ));
         }
         mana_theme::toggle_file(&looks::themes_dir(), &id, on)
            .map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   Ok(())
}

fn attach_css_and_install<'js>(
   ctx: &Ctx<'js>,
   themes: &Object<'js>,
   plugin: &str,
) -> rquickjs::Result<()> {
   let owner = plugin.to_owned();
   themes.set(
      "apply",
      Function::new(ctx.clone(), move |ctx: Ctx<'js>, id: String| {
         looks::apply_file(Owner::Js(owner.clone()), &id)
            .map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   let owner = plugin.to_owned();
   themes.set(
      "setCss",
      Function::new(ctx.clone(), move |css: String| {
         looks::set_css(Owner::Js(owner.clone()), &css)
      })?,
   )?;
   themes.set(
      "clear",
      Function::new(ctx.clone(), looks::clear_theme)?,
   )?;
   themes.set(
      "quickCss",
      Function::new(ctx.clone(), mana_theme::quick_css)?,
   )?;
   themes.set(
      "setQuickCss",
      Function::new(ctx.clone(), |ctx: Ctx<'js>, css: String| {
         mana_theme::set_quick_css(&css).map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   themes.set(
      "installUrl",
      Function::new(ctx.clone(), |ctx: Ctx<'js>, url: String| {
         mana_theme::install_theme_url(&looks::themes_dir(), &url)
            .map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   themes.set(
      "remove",
      Function::new(ctx.clone(), |ctx: Ctx<'js>, id: String| {
         mana_theme::delete_theme(&looks::themes_dir(), &id)
            .map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   themes.set(
      "openThemesDir",
      Function::new(ctx.clone(), || {
         let dir = looks::themes_dir();
         std::thread::spawn(move || gpui_theme::open_dir(&dir));
      })?,
   )?;
   Ok(())
}

fn attach_reload<'js>(
   ctx: &Ctx<'js>,
   themes: &Object<'js>,
   plugin: &str,
) -> rquickjs::Result<()> {
   let owner = plugin.to_owned();
   themes.set(
      "reload",
      Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
         if !mana_theme::is_supported() {
            return Ok(false);
         }
         if !looks::owns_file(&Owner::Js(owner.clone())) {
            return Ok(false);
         }
         mana_theme::reload_active()
            .map(|reloaded| reloaded.unwrap_or(false))
            .map_err(|err| Exception::throw_message(&ctx, &err))
      })?,
   )?;
   Ok(())
}
