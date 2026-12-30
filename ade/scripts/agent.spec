# Agent.rpm. installer.sh passes the version and the root with the files Agent.deb has too.
Name: agent
Version: %{version}
Release: 1
Summary: Coding agents in one window
License: GPL-3.0-only
URL: https://agent.rokartur.com
Requires: curl, xdg-utils
Recommends: vulkan-loader

# The binaries go in as they were built and tested.
%global __os_install_post %{nil}
%global debug_package %{nil}
%define _build_id_links none

%description
Sessions, reviews and pull requests of coding agents on your own plans.

%install
cp -a %{root}/usr %{buildroot}/

%files
%defattr(-,root,root)
/usr/lib/agent/
/usr/share/applications/com.rokartur.agent.desktop
/usr/share/icons/hicolor/256x256/apps/com.rokartur.agent.png
