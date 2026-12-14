# The release profile strips the binary, which leaves nothing for a debuginfo package.
%global debug_package %{nil}

Name:           versi
# Version, Release and the changelog are updated by .github/scripts/bump-version.sh when a release is prepared.
Version:        1.0.1
Release:        1%{?dist}
Summary:        Native desktop app for managing Node.js versions
License:        GPL-3.0-only
URL:            https://github.com/almeidx/versi
Source:         %{url}/archive/v%{version_no_tilde}/%{name}-%{version_no_tilde}.tar.gz

BuildRequires:  cargo
# scripts/third-party-licenses.sh downloads cargo-about with it.
BuildRequires:  /usr/bin/curl
BuildRequires:  gcc
BuildRequires:  pkgconfig(gtk+-3.0)
BuildRequires:  desktop-file-utils
# Owns the hicolor directories the icons install into.
Requires:       hicolor-icon-theme
# Loaded at run time for the tray icon, so rpm does not find the dependency itself.
Requires:       libayatana-appindicator-gtk3

%description
Versi installs, updates, sets the default and removes Node.js versions through
a version manager already on the system: fnm, nvm or pnpm. It shows the
life-cycle status and known vulnerabilities of each installed version.

%prep
%autosetup -n %{name}-%{version_no_tilde}

%build
cargo build --release --locked --package %{name}
scripts/third-party-licenses.sh target/THIRD-PARTY-LICENSES.txt

%install
install -Dpm 0755 target/release/%{name} -t %{buildroot}%{_bindir}
install -Dpm 0644 data/dev.almeidx.versi.desktop -t %{buildroot}%{_datadir}/applications
for icon in data/icons/hicolor/*/apps/%{name}.*; do
  install -Dpm 0644 "$icon" "%{buildroot}%{_datadir}/${icon#data/}"
done

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/dev.almeidx.versi.desktop

%files
%license LICENSE target/THIRD-PARTY-LICENSES.txt
%doc README.md
%{_bindir}/%{name}
%{_datadir}/applications/dev.almeidx.versi.desktop
%{_datadir}/icons/hicolor/*/apps/%{name}.png
%{_datadir}/icons/hicolor/*/apps/%{name}.svg

%changelog
* Wed Dec 02 2026 almeidx - 1.0.1-1
- Update to 1.0.1

* Tue Dec 01 2026 almeidx - 1.0.0-1
- Initial package
