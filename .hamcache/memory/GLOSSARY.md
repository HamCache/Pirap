# พิราบ

พิราบเป็นแอป desktop สำหรับเรียก ต่อ และทดสอบ API คำในไฟล์นี้คือคำที่ใช้ใน UI, โค้ด และเอกสาร

## พื้นที่ทำงาน

**Workspace**:
โฟลเดอร์ที่ผู้ใช้เลือก ซึ่งเก็บทุกอย่างของพิราบสำหรับงานหนึ่งงาน จะเป็น git repository หรือไม่ก็ได้
_Avoid_: Project

**Collection**:
กลุ่มของ **Request** ใน **Workspace** ที่ซ้อนโฟลเดอร์ได้

**Request**:
คำเรียก API หนึ่งรายการที่บันทึกไว้ พร้อมค่าตั้งและ script ของมัน
_Avoid_: API, Endpoint

**Request type**:
ชนิดของ **Request**: HTTP, GraphQL, gRPC, WebSocket, SSE หรือ Kafka ส่วน cURL เป็นวิธีเริ่ม **Request** จากคำสั่ง ไม่ใช่ชนิดที่เก็บลงไฟล์
_Avoid_: Protocol, Method

**Example**:
คำตอบที่บันทึกไว้กับ **Request** หนึ่ง พร้อมคำขอที่ทำให้ได้คำตอบนั้น ใช้ดูเป็นตัวอย่างและใช้สร้าง **Mock response**
_Avoid_: Saved response

**Team package**:
โค้ด JavaScript ที่ทีมใช้ร่วมกันใน script ด้วยชื่อแบบ `@team/name` เก็บเป็นไฟล์ใน **Workspace**
_Avoid_: Postman package

**Environment**:
ชุดตัวแปรที่มีชื่อ ซึ่งใช้ทีละชุด เช่น dev หรือ staging เป็นของส่วนกลาง ทุก **Collection** ใช้ร่วมกัน
_Avoid_: ENV profile

**Vars**:
ตัวแปรของ **Collection** หรือโฟลเดอร์หนึ่ง มีแค่ Key กับ Value และไม่เปลี่ยนตาม **Environment** ที่เลือก **Environment** ชนะเมื่อชื่อตรงกัน
_Avoid_: Environment ของ Collection

**Secret**:
ตัวแปรที่ติดป้ายลับ ไม่ว่าจะอยู่ใน **Environment**, **Collection**, โฟลเดอร์, **Flow** หรือ global ค่าของมันไม่เข้า git และไม่ปรากฏใน **History**

**Local value**:
ค่าของตัวแปรที่ script ตั้งไว้ในเครื่องนี้ ใช้ก่อนค่าใน **Environment** และไม่เข้า git จนกว่าผู้ใช้กดบันทึกลง **Environment**
_Avoid_: Current value

**Draft**:
การแก้ไข **Request**, **Collection**, โฟลเดอร์, **Environment**, **Flow**, **NFT** หรือ **Load test** ที่ยังไม่บันทึก รวมรายการใหม่ที่ยังไม่เคยบันทึก ผูกกับ git branch ที่เริ่มแก้

**Dev Tools**:
แผงเหนือ Footer bar ที่มีแท็บ Console, Network, Performance และ Terminal รายการในนั้นอยู่ในหน่วยความจำเท่านั้น จึงไม่ใช่ **History**
_Avoid_: Log

**Tab**:
รายการหนึ่งที่เปิดค้างไว้ในเมนูหนึ่ง แต่ละเมนูมีชุด **Tab** ของตัวเอง การปิด **Tab** ไม่ได้ลบ **Draft**

## การจำลอง

**Mock Server**:
server ในเครื่องที่ตอบแทน API จริงจากไฟล์ใน **Workspace** เริ่มเมื่อผู้ใช้กดเท่านั้น
_Avoid_: Stub, Fake server

**Route**:
method กับ path หนึ่งคู่ใน **Mock Server** ภาษาไทยใช้ว่า เส้นทาง
_Avoid_: Endpoint

**Mock response**:
คำตอบหนึ่งแบบของ **Route** ใช้เมื่อเงื่อนไขของมันตรง หรือเป็นคำตอบหลักเมื่อไม่มีข้อไหนตรง ถ้าสร้างจาก **Example** จะเป็นสำเนาที่จำต้นฉบับไว้

## AI

**MCP**:
ช่องทางที่โปรแกรม AI ใช้สั่งพิราบ ผ่านเครื่องมือที่มีชื่อและสิทธิ์ต่อ **Workspace**

**Provider**:
โปรแกรม AI ที่ผู้ใช้เลือกใน **AI panel** เช่น Claude Code เป็นของผู้ใช้เองในเครื่อง ไม่ใช่ส่วนของพิราบ
_Avoid_: Assistant, Bot, Agent

**AI panel**:
แผงด้านขวาที่ผู้ใช้คุยกับ **Provider** และเห็นทุกขั้นที่มันทำกับงาน

## การทดสอบ

**Flow**:
**Collection** ชนิดพิเศษที่ต่อ **Step** เป็นผังด้วยเส้น และรันทีละกล่องตามเส้น ยกเว้นในกรอบทำพร้อมกัน (Parallel) ที่หลายเลนรันพร้อมกัน เห็นใน tree ของหน้า Request ด้วย และลบได้ที่เมนู Flows

**Step**:
สำเนาของ **Request** ใน **Flow** ที่แก้แยกจาก **Source request** ได้

**Shared value**:
ค่าที่เก็บจากคำตอบของ **Step** หนึ่งให้ **Step** ถัดไปใช้ ใน Loop ใช้ค่าของรอบก่อน (previous round) ได้ อยู่เฉพาะระหว่างการรัน **Flow** ครั้งนั้น ต่างจาก **Local value** ที่อยู่ต่อหลังรัน
_Avoid_: ตัวแปรของ Flow

**Source request**:
**Request** ที่ **Step** ถูกคัดลอกมา

**NFT**:
Non-Functional Test ชุดเกณฑ์ผ่านหรือไม่ผ่านที่ใช้ตรวจ **Flow** หนึ่งรายการหรือมากกว่า ในเรื่องที่ไม่ใช่ความถูกต้องของคำตอบ
_Avoid_: Non-fungible token

**Load test**:
การยิงซ้ำจำนวนมากตามแผนโหลดด้วยคำแบบ k6 มีสองแบบ คือ **Load plan** กับ **k6 script**

**Load plan**:
**Load test** ที่ตั้งค่าในฟอร์มและยิง **Request** หนึ่งรายการด้วยตัวยิงของพิราบ ภาษาไทยใช้ว่า แผนในพิราบ

**k6 script**:
**Load test** ที่เป็นไฟล์ script ของ k6 ใน **Workspace** และรันด้วย k6 ที่ผู้ใช้ติดตั้งไว้ในเครื่อง ภาษาไทยใช้ว่า Script ของ k6

## บันทึก

**History**:
บันทึกเหตุการณ์ใน **Workspace** ที่เพิ่มต่อท้ายอย่างเดียว บอกว่าใครทำอะไร เมื่อไร บน branch ไหน และค่าเปลี่ยนจากอะไรเป็นอะไร
_Avoid_: Log
