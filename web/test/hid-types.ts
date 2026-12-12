import type { HIDDeviceLike } from "../src/index.js";

const basic = {
  opened: false,
  vendorId: 0x054c,
  productId: 0x0ce6,
  productName: "DualSense",
  async open() {},
  async close() {},
};

// @ts-expect-error Opening a device also needs report collections, I/O and input listeners.
const _incomplete: HIDDeviceLike = basic;

const device: HIDDeviceLike = {
  ...basic,
  collections: [{ outputReports: [{ reportId: 0x32 }] }],
  async sendReport() {},
  async receiveFeatureReport() {
    return new DataView(new ArrayBuffer(1));
  },
  addEventListener() {},
  removeEventListener() {},
};

device.addEventListener("inputreport", (event) => {
  const firstByte: number = event.data.getUint8(0);
  void device.sendReport(event.reportId, Uint8Array.of(firstByte));
});
