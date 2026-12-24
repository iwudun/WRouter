# WRouter Linux 桌面壳 RPM spec（0.3.1 起）。
#
# 载荷由 scripts/build-linux-desktop.mjs 产出的 Linux 桌面 AppImage 解包装配：
#   usr/bin/wrouter-desktop (glibc 2.28 基线，cargo-zigbuild 构建)
#   usr/bin/wrouter-capabilities.json（与可执行文件同级）
#   wrouter.desktop / wrouter.png / usr/share/doc/wrouter-desktop/（许可与声明）
#
# 构建（容器内，沿用共享构建镜像 wrouter-linux-builder:v2）：
#   rpmbuild -bb --define "_topdir /tmp/rpmbuild-desktop" \
#             --define "_wr_version 0.3.2" \
#             --define "_wr_stage /tmp/desktop-src" \
#             packaging/wrouter-desktop.spec
#
# 与无界面 wrouter.spec 拆成两个包：桌面壳内置后端，会占用 3460/3462；
# 同一机器需先停用 systemd 用户服务 wrouter.service，避免端口冲突。

%{!?_wr_version:%define _wr_version 0.0.0}
%{!?_wr_stage:%define _wr_stage /tmp/desktop-src}

Name:           wrouter-desktop
Version:        %{_wr_version}
Release:        1%{?dist}
Summary:        WRouter - local AI gateway desktop shell (CPUI native UI)
License:        MIT
URL:            https://github.com/iwudun/WRouter
BuildArch:      x86_64

# 二进制仅直接依赖 glibc >= 2.28；X11/Wayland/fontconfig 由运行时 dlopen，
# 这里显式声明桌面会话的常规运行库（关闭 AutoReq，避免宿主构建环境漂移）。
AutoReq:        no
Requires:       glibc >= 2.28
Requires:       fontconfig
Requires:       libwayland-client
Requires:       libX11
Requires:       libxcb
Requires:       libxkbcommon
Requires:       libxkbcommon-x11

%description
WRouter 本地 AI 网关的 Linux 桌面端（CPUI 原生桌面壳，与 Windows 同一套 UI）。

壳内同进程托管后端，安装后可从应用菜单启动 WRouter，也可执行
wrouter-desktop。数据目录与无界面后端共用 ~/.wrouter/。

若机器上启用了 systemd 用户服务 wrouter.service，请先停用后再启动桌面端，
避免两者同时占用 127.0.0.1:3460 / 3462。

%prep

%build

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}%{_libexecdir}/wrouter
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}%{_datadir}/applications
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/128x128/apps
mkdir -p %{buildroot}%{_datadir}/doc/wrouter-desktop/licenses

install -m 0755 %{_wr_stage}/usr/bin/wrouter-desktop \
  %{buildroot}%{_libexecdir}/wrouter/wrouter-desktop
install -m 0644 %{_wr_stage}/usr/bin/wrouter-capabilities.json \
  %{buildroot}%{_libexecdir}/wrouter/wrouter-capabilities.json
ln -s %{_libexecdir}/wrouter/wrouter-desktop %{buildroot}%{_bindir}/wrouter-desktop

install -m 0644 %{_wr_stage}/wrouter.desktop \
  %{buildroot}%{_datadir}/applications/wrouter.desktop
install -m 0644 %{_wr_stage}/wrouter.png \
  %{buildroot}%{_datadir}/icons/hicolor/128x128/apps/wrouter.png

install -m 0644 %{_wr_stage}/usr/share/doc/wrouter-desktop/LICENSE \
  %{buildroot}%{_datadir}/doc/wrouter-desktop/LICENSE
install -m 0644 %{_wr_stage}/usr/share/doc/wrouter-desktop/THIRD_PARTY_NOTICES.md \
  %{buildroot}%{_datadir}/doc/wrouter-desktop/THIRD_PARTY_NOTICES.md
for f in %{_wr_stage}/usr/share/doc/wrouter-desktop/licenses/*; do
  install -m 0644 "$f" %{buildroot}%{_datadir}/doc/wrouter-desktop/licenses/
done

%files
%{_bindir}/wrouter-desktop
%{_libexecdir}/wrouter/wrouter-desktop
%{_libexecdir}/wrouter/wrouter-capabilities.json
%{_datadir}/applications/wrouter.desktop
%{_datadir}/icons/hicolor/128x128/apps/wrouter.png
%{_datadir}/doc/wrouter-desktop

%changelog
* Mon Dec 24 2026 WRouter Team - %{_wr_version}-1
- 0.3.2: 改用 mimalloc 分配器降低请求后的 RSS 留存；Linux 桌面同时提供 AppImage 与 RPM，
  Windows/Linux 产物统一 wrouter-desktop 命名。
- 0.3.1: 新增 Linux 桌面壳（复用 Windows CPUI 桌面 UI，glibc 2.28 基线）,
  与无界面 wrouter RPM 分为独立安装包。
