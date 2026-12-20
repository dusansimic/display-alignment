# SPDX-License-Identifier: BSD-2-Clause
project(
  'display-alignment',
  'rust',
  # No version here: the version comes from the git tag (see src/meson.build).
  version: '0',
  license: 'BSD-2-Clause',
  meson_version: '>= 1.1',
)

i18n = import('i18n')
gnome = import('gnome')

base_id = 'me.dusansimic.DisplayAlignment'
path_id = '/me/dusansimic/DisplayAlignment'
gettext_package = meson.project_name()

if get_option('profile') == 'development'
  profile = 'Devel'
  app_id = base_id + '.Devel'
else
  profile = ''
  app_id = base_id
endif

prefix = get_option('prefix')
bindir = prefix / get_option('bindir')
datadir = prefix / get_option('datadir')
localedir = prefix / get_option('localedir')
pkgdatadir = datadir / meson.project_name()

dependency('glib-2.0', version: '>= 2.80')
dependency('gtk4', version: '>= 4.10')
dependency('libadwaita-1', version: '>= 1.8')

subdir('data')
subdir('src')
subdir('po')

gnome.post_install(
  gtk_update_icon_cache: true,
  update_desktop_database: true,
)
