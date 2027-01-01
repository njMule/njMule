Two firewalled clients now meet with the help of their eD2K servers; 0.11.0 only had the messages for
it and never sent them:
- by LowID hole punching, the `PR_NAT` registry or NAT callbacks, whichever the server offers, also
  for a source on another server of the list that takes such requests;
- firewalled sources are exchanged with other clients along with the ways to them (server, address
  and UDP ports, Kad buddy), and asked over the simplest one;
- an open client offers a firewalled one to be its Kad buddy, taken over the connection they have;
- what the login tells the server of all this is now true: it is announced only while Kad's UDP port
  is there to use and neither a proxy nor required obfuscation rules it out.
