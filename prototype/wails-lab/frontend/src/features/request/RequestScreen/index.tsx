import { memo } from "react";
import { WindowFrame } from "@lab/core/components/WindowFrame";
import { RequestList } from "@lab/features/request/RequestList";
import { RequestPanel } from "@lab/features/request/RequestPanel";
import "./request.css";

const SIDE = <RequestList />;

const RequestScreen = memo(function RequestScreen() {
  return (
    <WindowFrame view="request" sideLabel="รายการ request" mainLabel="Request ที่เปิดอยู่" side={SIDE}>
      <RequestPanel />
    </WindowFrame>
  );
});

RequestScreen.displayName = "RequestScreen";

export { RequestScreen };
