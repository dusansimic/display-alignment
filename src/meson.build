# SPDX-License-Identifier: BSD-2-Clause

conf = configuration_data()
conf.set_quoted('APP_ID', app_id)
conf.set_quoted('PATH_ID', path_id)
conf.set_quoted('PROFILE', profile)
conf.set_quoted('GETTEXT_PACKAGE', gettext_package)
conf.set_quoted('LOCALEDIR', localedir)
conf.set_quoted('RESOURCES_FILE', pkgdatadir / 'resources.gresource')
conf.set_quoted('BUILD_RESOURCES_FILE', gresource.full_path())
# vcs_tag() fills this placeholder in a second pass.
conf.set('VCS_TAG', '@VCS_TAG@')

config_in = configure_file(
  input: 'config.rs.in',
  output: 'config.rs.in',
  configuration: conf,
)

# The version comes only from the git tag. `git describe` gives v0.1.0 on a tag,
# v0.1.0-5-gabc1234 between tags; without git or tags the fallback is used.
config_rs = vcs_tag(
  command: ['git', 'describe', '--tags', '--match', 'v*', '--dirty=+'],
  fallback: '0.0.0-dev',
  input: config_in,
  output: 'config.rs',
)

cargo = find_program('cargo', required: true)

cargo_options = ['--manifest-path', meson.project_source_root() / 'Cargo.toml']
cargo_options += ['--target-dir', meson.project_build_root() / 'src']
cargo_env = [
  'DA_BUILD_DIR=' + meson.project_build_root(),
]

if get_option('buildtype') == 'release'
  cargo_options += ['--release']
  rust_target = 'release'
else
  rust_target = 'debug'
endif

cargo_build = custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  output: meson.project_name(),
  console: true,
  install: true,
  install_dir: bindir,
  depends: [config_rs, resources],
  command: [
    'env', cargo_env,
    cargo, 'build', cargo_options,
    '&&',
    'cp', 'src' / rust_target / meson.project_name(), '@OUTPUT@',
  ],
)
