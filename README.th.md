<p align="center">
  <img src=".hamcache/design/assets/app-icon/pirap-icon.svg" alt="โลโก้พิราบ รูปนกพิราบสื่อสาร" width="112" height="112">
</p>

# พิราบ (Pirap)

[English](README.md) · **ภาษาไทย**

**ไม่ต้องสมัคร ไม่มีคลาวด์ ไม่ติดตามคุณ**

พิราบจะเป็นแอปเรียก API บน macOS, Windows และ Linux ที่เก็บทุกอย่างเป็นไฟล์ในโฟลเดอร์ที่คุณเลือก และเปลี่ยนหน้าจอตาม git branch ส่วน Windows กับ Linux จะมีการ build และทดสอบอัตโนมัติ และต้องอาศัย community ช่วยรายงานและแก้ปัญหา

> [!IMPORTANT]
> ยังไม่มีแอปให้ดาวน์โหลด ช่วง 0 ซึ่งเป็นตัวทดลองที่ทิ้งได้ทำเสร็จแล้ว และช่วงต่อไปคือช่วง 1 repo นี้มีแผน แบบร่างหน้าจอ งานออกแบบ ตัวทดลอง และเว็บเอกสาร

## แผน

พิราบจะเขียนด้วย Go กับ [Wails](https://wails.io/), React และ TypeScript แบ่งเป็น 9 ช่วง:

| ช่วง | มีอะไร | รุ่น | สถานะ |
| --- | --- | --- | --- |
| 0 | ตัวทดลองที่ทิ้งได้ ลองหน้าต่าง ช่องเขียนโค้ด และวัดหน่วยความจำกับดิสก์ | ไม่มี | เสร็จแล้ว |
| 1 | โฟลเดอร์งาน, git, Environment, ค่าลับ และ History | 0.1.0 | ยังไม่เริ่ม |
| 2 | request แบบ HTTP และ GraphQL กับ `pm` script | 0.2.0 | ยังไม่เริ่ม |
| 3 | นำเข้าและส่งออก OpenAPI, Postman, Insomnia, Bruno, HAR และ cURL รวมถึง gRPC, SSE, WebSocket และ Kafka | 0.3.0 | ยังไม่เริ่ม |
| 7 | Mock server ในเครื่องที่ตอบแทน API จริง | 0.4.0 | ยังไม่เริ่ม |
| 4 | Flow บนผืนงาน และ NFT (Non-Functional Test) | 0.5.0 | ยังไม่เริ่ม |
| 5 | Load test ที่ใช้คำแบบ k6 และรัน script ของ k6 ได้ | 0.6.0 | ยังไม่เริ่ม |
| 6 | MCP server ในเครื่องสำหรับโปรแกรม AI ปิดไว้จนกว่าคุณจะเปิด | 0.7.0 | ยังไม่เริ่ม |
| 8 | แผง AI ในแอป ใช้ API key ของคุณเอง | 0.8.0 | ยังไม่เริ่ม |

**[pirap.hamcache.work](https://pirap.hamcache.work/)** อธิบายแบบของแต่ละฟีเจอร์เป็นภาษาอังกฤษ ช่วง 7 สร้างต่อจากช่วง 3 ถ้าจะอ่านแผน ให้ดาวน์โหลด repo แล้วเปิด [`plan.html`](.hamcache/history/pirap-api-client/plan.html) ในเบราว์เซอร์ เพราะ GitHub แสดงแค่ source ของไฟล์

## โปรเจกต์พี่น้อง

[axum-autodoc](https://axum-autodoc.hamcache.work/) เป็น Rust crate ที่เผยแพร่แล้ว ใช้สร้างเอกสาร OpenAPI จาก handler ของ axum ตามแผน พิราบจะนำเข้าเอกสารนั้นแล้วเรียก API ได้

## สนับสนุน

พิราบจะเป็นแอปฟรีและ open source ช่วยสนับสนุนได้ทาง [GitHub Sponsors](https://github.com/sponsors/jirapat-su)

## สัญญาอนุญาต

Copyright (c) 2026 Jirapat Sukhonthapong

ใช้ได้ภายใต้ [Apache License, Version 2.0](LICENSE-APACHE) หรือ [MIT license](LICENSE-MIT) โดยเลือกอย่างใดอย่างหนึ่ง
