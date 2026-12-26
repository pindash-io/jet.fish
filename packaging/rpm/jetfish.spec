Name:           jetfish
Version:        %{version}
Release:        1%{?dist}
Summary:        GPU-accelerated terminal emulator in Rust and wgpu
License:        Apache-2.0 OR MIT
URL:            https://jet.fish
Requires:       fontconfig libxkbcommon wayland-client vulkan-loader

%description
The terminal for the long way home.

%install
install -Dm755 %{_sourcedir}/jetfish %{buildroot}%{_bindir}/jetfish
install -Dm644 %{_sourcedir}/LICENSE-APACHE %{buildroot}%{_licensedir}/%{name}/LICENSE-APACHE
install -Dm644 %{_sourcedir}/LICENSE-MIT %{buildroot}%{_licensedir}/%{name}/LICENSE-MIT

%files
%license LICENSE-APACHE LICENSE-MIT
%{_bindir}/jetfish
