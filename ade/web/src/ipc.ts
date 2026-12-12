import { invoke } from "@tauri-apps/api/core";

export const appVersion = () => invoke<string>("version");

export const reportFirstPaint = () => invoke("first_paint", { userAgent: navigator.userAgent });
