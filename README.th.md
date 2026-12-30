<p align="center">
  <img src="docs/public/logo.svg" alt="โลโก้พิราบ รูปนกพิราบสื่อสาร" width="112" height="112">
</p>

# พิราบ (Pirap)

[English](README.md) · **ภาษาไทย**

พิราบเป็นแอปเรียก API บน macOS ที่วางแผนเขียนด้วย Rust ใช้ส่ง request ต่อเป็น Flow ตรวจ Flow ด้วย NFT และยิง load test โดยเก็บทุกอย่างเป็นไฟล์ในโฟลเดอร์ที่คุณเลือก

> [!NOTE]
> พิราบอยู่ระหว่างพัฒนา ตกลงแบบแล้วแต่ยังไม่ได้สร้างแอป จึงยังไม่มีอะไรให้ติดตั้ง แต่ละรุ่นจะเป็นไฟล์ DMG ที่ [GitHub Releases](https://github.com/HamCache/Pirap/releases) ตามที่[หน้าติดตั้ง](https://pirap.hamcache.work/guide/install)อธิบาย ดูลำดับการสร้างได้ที่[หน้าสถานะ](https://pirap.hamcache.work/guide/status)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/screens/request-dark.webp">
  <img src="docs/public/screens/request-light.webp" alt="แบบร่างหน้า Request มีช่องเขียน script และคำตอบ 201 Created">
</picture>

*แบบร่างหน้า Request*

## ออกแบบให้ทำอะไรได้

- **เก็บงานไว้ในโฟลเดอร์** Request, Environment, Flow และการทดสอบเป็นไฟล์ YAML หน้าจอเปลี่ยนตาม git branch และค่าลับไม่เข้า git
- **ส่ง request** HTTP, GraphQL, SSE และ WebSocket เขียน `pm` script ได้พร้อม autocomplete
- **นำเข้าและส่งออก** OpenAPI, Postman, Insomnia, Bruno, HAR และ cURL พร้อมรายงานส่วนที่แปลงไม่ได้
- **ทดสอบ** Flow บนผืนงาน, NFT (Non-Functional Test) และ load test ที่ใช้คำและ script แบบ k6
- **ใช้กับโปรแกรม AI** มี MCP server ในเครื่องที่ไม่ส่งค่าที่ติดป้ายลับออกไป และปิดไว้จนกว่าคุณจะเปิด
- **เก็บประวัติ** History บอกว่าใครเปลี่ยนอะไร เมื่อไร และบน branch ไหน

## เอกสาร

**[pirap.hamcache.work](https://pirap.hamcache.work/)** อธิบายแต่ละฟีเจอร์เป็นภาษาอังกฤษ ถ้าจะเปิดเว็บนี้ในเครื่อง ต้องมี [Bun](https://bun.sh/) ก่อน:

```sh
cd docs
bun install
bun run dev
```

terminal จะแสดงที่อยู่ให้เปิดในเบราว์เซอร์

## โปรเจ็คพี่น้อง

[axum-autodoc](https://axum-autodoc.hamcache.work/) เป็น Rust crate ที่เผยแพร่แล้ว ใช้สร้างเอกสาร OpenAPI จาก handler ของ axum พิราบออกแบบให้นำเข้าเอกสารนั้นแล้วเรียก API ได้ ดู[วิธีใช้คู่กัน](https://pirap.hamcache.work/guide/axum-autodoc)

## สัญญาอนุญาต

Copyright (c) 2026 Jirapat Sukhonthapong

ใช้ได้ภายใต้ [Apache License, Version 2.0](LICENSE-APACHE) หรือ [MIT license](LICENSE-MIT) โดยเลือกอย่างใดอย่างหนึ่ง
