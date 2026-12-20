# SPDX-License-Identifier: BSD-2-Clause

# --- Blueprint UI files -> GtkBuilder XML --------------------------------------
blueprint_compiler = find_program('blueprint-compiler')

blueprints = custom_target(
  'blueprints',
  input: files('../src/ui/window.blp'),
  output: '.',
  command: [
    blueprint_compiler, 'batch-compile',
    '@OUTPUT@', '@CURRENT_SOURCE_DIR@/../src/ui', '@INPUT@',
  ],
)

# --- gresource --------------------------------------------------------------------
resources = gnome.compile_resources(
  'resources',
  'resources.gresource.xml',
  gresource_bundle: true,
  source_dir: meson.current_build_dir(),
  dependencies: blueprints,
  install: true,
  install_dir: pkgdatadir,
)
gresource = resources

# --- Desktop file -----------------------------------------------------------------
data_conf = configuration_data()
data_conf.set('APP_ID', app_id)
data_conf.set('BINARY', meson.project_name())
data_conf.set('GETTEXT_PACKAGE', gettext_package)

desktop_in = configure_file(
  input: 'me.dusansimic.DisplayAlignment.desktop.in',
  output: app_id + '.desktop.in',
  configuration: data_conf,
)

desktop_file = i18n.merge_file(
  input: desktop_in,
  output: app_id + '.desktop',
  type: 'desktop',
  po_dir: '../po',
  install: true,
  install_dir: datadir / 'applications',
)

# --- Metainfo ---------------------------------------------------------------------
metainfo_in = configure_file(
  input: 'me.dusansimic.DisplayAlignment.metainfo.xml.in',
  output: app_id + '.metainfo.xml.in.pre',
  configuration: data_conf,
)

# <releases> are generated from the annotated v* git tags (no version in files).
python = find_program('python3')
metainfo_releases = custom_target(
  'metainfo-releases',
  input: metainfo_in,
  output: app_id + '.metainfo.xml.in',
  command: [
    python, files('../build-aux/gen-releases.py'),
    '--git-dir', meson.project_source_root(),
    '@INPUT@', '@OUTPUT@',
  ],
  build_always_stale: true,
)

metainfo_file = i18n.merge_file(
  input: metainfo_releases,
  output: app_id + '.metainfo.xml',
  type: 'xml',
  po_dir: '../po',
  install: true,
  install_dir: datadir / 'metainfo',
)

alias_target('metainfo', metainfo_file)
alias_target('desktop', desktop_file)

# --- Icons ------------------------------------------------------------------------
install_data(
  'icons/me.dusansimic.DisplayAlignment.svg',
  rename: app_id + '.svg',
  install_dir: datadir / 'icons/hicolor/scalable/apps',
)
install_data(
  'icons/me.dusansimic.DisplayAlignment-symbolic.svg',
  rename: app_id + '-symbolic.svg',
  install_dir: datadir / 'icons/hicolor/symbolic/apps',
)
