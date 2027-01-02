<p align="center">
  <img src="docs/public/logo.svg" alt="โลโก้พิราบ รูปนกพิราบสื่อสาร" width="112" height="112">
</p>

# พิราบ (Pirap)

[English](README.md) · **ภาษาไทย**

**ไม่ต้องสมัคร ไม่มีคลาวด์ ไม่ติดตามคุณ**

พิราบเป็นแอปเรียก API บน macOS เขียนด้วย Rust เก็บทุกอย่างเป็นไฟล์ในโฟลเดอร์ที่คุณเลือก และเปลี่ยนหน้าจอตาม git branch

> [!NOTE]
> รุ่น 0.2 เป็นก้าวที่สองจากเก้าก้าวไปถึง 1.0.0 ส่ง request แบบ HTTP และ GraphQL รัน `pm` script และจัดการ Environment ค่าลับ และ History ได้ ดูครบทุกรุ่นได้ที่[หน้าสถานะ](https://pirap.hamcache.work/guide/status)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/screens/request-dark.webp">
  <img src="docs/public/screens/request-light.webp" alt="หน้า Request มีรายการ Collection แท็บ Params ของ request ชื่อ Create order และ response ที่มีสถานะ 201 Created เนื้อหา JSON และผลทดสอบที่ผ่าน">
</picture>

*หน้า Request กับข้อมูลตัวอย่าง*

## ตอนนี้ทำอะไรได้

- **งานอยู่ในโฟลเดอร์ของคุณ** request และ Environment แต่ละตัวเป็นไฟล์ YAML ข้างโค้ด ส่วนค่าลับ ประวัติ และร่างอยู่ในไฟล์ที่ git ไม่เก็บ
- **ส่ง request แบบ HTTP และ GraphQL** จัดกลุ่มเป็น Collection และโฟลเดอร์ เลือก Auth ได้ 12 แบบ และมี Collection ตัวอย่างให้ลอง
- **ทดสอบด้วย script** รันก่อนส่ง request และหลังได้ response ใช้คำสั่ง `pm` ที่ script ของ Postman ใช้กันบ่อย
- **หน้าจอเปลี่ยนตาม git branch** สิ่งที่แก้ค้างไว้อยู่กับ branch ที่แก้ สลับ branch แล้ว stage ไฟล์และ commit จากพิราบได้ พิราบเขียนลง git เฉพาะตอนคุณกดปุ่ม และไม่ push หรือเขียนทับสิ่งที่คุณแก้
- **ใช้ตัวแปรที่มีอยู่แล้วได้** นำเข้าจาก `.env`, `.envrc`, Cargo config, Docker Compose, JSON และ YAML แล้วส่งออกเป็น `.env`, JSON หรือ Postman environment
- **รหัสไม่หลุดลงไฟล์โดยไม่ตั้งใจ** พิราบถามก่อนเขียนค่าที่ดูเหมือนรหัสผ่านหรือ key ลงไฟล์ YAML
- **มี History** บอกว่าใครเปลี่ยนหรือส่งอะไร เมื่อไร และบน branch ไหน โดยซ่อนค่าลับไว้
- **ใช้ได้ทั้งภาษาอังกฤษและไทย** มีธีมสว่างและมืด

## อะไรจะตามมา

| รุ่น | มีอะไรเพิ่ม |
| --- | --- |
| 0.3.0 | นำเข้าและส่งออก OpenAPI, Postman, Insomnia, Bruno, HAR และ cURL รวมถึง SSE, WebSocket และ webhook |
| 0.4.0 | Mock server ในเครื่องที่ตอบแทน API จริง |
| 0.5.0 | Flow บนผืนงาน และ NFT (Non-Functional Test) |
| 0.6.0 | Load test ที่ใช้คำแบบ k6 และรัน script ของ k6 ได้ |
| 0.7.0 | MCP server ในเครื่องสำหรับโปรแกรม AI ปิดไว้จนกว่าคุณจะเปิด |
| 0.8.0 | แผง AI ในแอป ที่ใช้โปรแกรม AI ที่คุณมีอยู่แล้ว |

## ติดตั้ง

1. ดาวน์โหลด `Pirap-<version>.dmg` จาก [GitHub Releases](https://github.com/HamCache/Pirap/releases/latest) ใช้ได้กับ Mac ทั้งชิป Apple และ Intel ที่เป็น macOS 13.0 ขึ้นไป
2. เปิดไฟล์แล้วลาก **Pirap** ไปที่ **Applications**
3. เปิดพิราบ macOS จะบอกว่าตรวจสอบแอปไม่ได้ เพราะแอปยังไม่ผ่าน notarization ของ Apple ให้ปิดข้อความนั้น
4. เปิด **System Settings** ไปที่ **Privacy & Security** แล้วกด **Open Anyway**

[หน้าติดตั้ง](https://pirap.hamcache.work/guide/install)มีวิธีตรวจไฟล์ที่ดาวน์โหลดด้วย

## เอกสาร

**[pirap.hamcache.work](https://pirap.hamcache.work/)** อธิบายแต่ละฟีเจอร์เป็นภาษาอังกฤษ ถ้าจะเปิดเว็บนี้ในเครื่อง ต้องมี [Bun](https://bun.sh/) ก่อน:

```sh
cd docs
bun install
bun run dev
```

terminal จะแสดงที่อยู่ให้เปิดในเบราว์เซอร์

## พัฒนาต่อ

ตัวแอปเป็น Cargo workspace อยู่ใน [`packages/`](packages/README.md) คำสั่ง `./tasks/check.sh` รันการตรวจทุกอย่างที่ CI รัน และต้องมี [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) กับ [Bun](https://bun.sh/) ถ้าแก้แค่เอกสาร ใช้ `./tasks/check.sh docs` ก็พอ

## โปรเจกต์พี่น้อง

[axum-autodoc](https://axum-autodoc.hamcache.work/) เป็น Rust crate ที่เผยแพร่แล้ว ใช้สร้างเอกสาร OpenAPI จาก handler ของ axum พิราบจะนำเข้าเอกสารนั้นแล้วเรียก API ได้ตั้งแต่รุ่น 0.3.0 ดู[วิธีใช้คู่กัน](https://pirap.hamcache.work/guide/axum-autodoc)

## สนับสนุน

พิราบเป็นแอปฟรีและ open source เป้าหมายแรกคือค่า Apple Developer Program ปีละ 99 USD เพื่อให้ macOS เปิดพิราบได้โดยไม่ต้องกด **Open Anyway** ช่วยสนับสนุนได้ทาง [GitHub Sponsors](https://github.com/sponsors/jirapat-su)

## สัญญาอนุญาต

Copyright (c) 2026 Jirapat Sukhonthapong

ใช้ได้ภายใต้ [Apache License, Version 2.0](LICENSE-APACHE) หรือ [MIT license](LICENSE-MIT) โดยเลือกอย่างใดอย่างหนึ่ง
