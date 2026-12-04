System service for Windows that will manage the client systems configuration, packages and updates. It could be installed trough either autounattend.xml, pre-built system image or an installer executable

It would setup the system with the wanted packages, group policy settings and branding. When the system is ready it would host a DHCP server for p2p iPXE mesh network so other clients can benefit from the current system

The service will check periodically for updates and changes in the master configuration