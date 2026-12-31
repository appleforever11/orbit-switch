from pathlib import Path
import sys
root=Path(sys.argv[1])
h=root/'s2_usb.h'
s=h.read_text()
s=s.replace('Orbit OunceDVR 1','Orbit Combo 2').replace('0x0102,','0x0108,')
s=s.replace('} S2UsbDevice;', '    S2UsbInterface files;\n    S2UsbEndpoint files_in, files_out;\n} S2UsbDevice;')
start=s.index('    struct usb_interface_descriptor intf_desc')
end=s.index('    s2_usb_ep_set_zlt(&dev->ep_in')
desc=s[start:end].replace('dev->intf','dev->files').replace('dev->ep_','dev->files_').replace('| 0x01','| 0x02').replace('bInterfaceNumber   = 0x00','bInterfaceNumber   = 0x01').replace('bInterfaceSubClass = 0xFF','bInterfaceSubClass = 0x52').replace('bInterfaceProtocol = 0xFF','bInterfaceProtocol = 0x46')
assert desc.count('| 0x02')==4 and '0x52' in desc and '0x46' in desc
s=s[:end]+'''    rc=s2_usb_register_interface(&dev->files,1);
    if(R_FAILED(rc)) goto fail;
    {
'''+desc+'''
    }
'''+s[end:]
assert s.count('s2_usb_endpoint_close(&dev->ep_in);')==2
s=s.replace('s2_usb_endpoint_close(&dev->ep_in);','''s2_usb_endpoint_close(&dev->files_in);
    s2_usb_endpoint_close(&dev->files_out);
    s2_usb_interface_close(&dev->files);
    s2_usb_endpoint_close(&dev->ep_in);''')
assert '0x0108,' in s
h.write_text(s)
p=root/'main.c'
s=p.read_text().replace('OrbitUSB2','OrbitCombo')
s=s.replace('extern void orbit_tick(bool active);','#include "files.h"\nextern void orbit_tick(bool active);')
s=s.replace('s2_usb_dev_close(&g_usb_dev);','orbit_files_stop();\n                s2_usb_dev_close(&g_usb_dev);')
s=s.replace('if (st != UsbState_Configured) {','if (st != UsbState_Configured) {\n            orbit_files_stop();')
s=s.replace('        if (!s2_usb_rx_is_posted()) {','        orbit_files_start();\n        if (!s2_usb_rx_is_posted()) {')
assert s.count('orbit_files_start();')==1
p.write_text(s)
s=p.read_text()
needle='                    if ((pkt.magic == 0x3150524fU'
assert s.count(needle)==1
s=s.replace(needle,'''                    if (xfer_sz!=40 && xfer_sz!=52) continue;
                    armDCacheFlush(rx_buf,xfer_sz);
                    if (!paired((const u8 *)rx_buf+xfer_sz-32)) continue;
                    xfer_sz-=32;
'''+needle)
p.write_text(s)
