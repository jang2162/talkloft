#!/usr/bin/env node
// 업데이트 파일의 서명(.sig)을 앱에 든 공개키로 확인한다(distribution.md 「자동 업데이트 산출물」).
//
//   node scripts/verify-updater-signature.mjs <파일> <파일.sig> <판> <공개키(tauri.conf.json 의 pubkey 와 같은 base64)>
//
// `tauri signer sign` 은 비밀키가 앱의 공개키와 짝인지 보지 않는다. 짝이 어긋난 채 게시하면 설치된 앱이 업데이트를 모두
// 거절하고, 게시한 뒤에는 되돌릴 수 없다. 앱(플러그인)이 보는 것과 같은 셋을 본다: 파일 서명, 신뢰 주석 서명, 주석의 판.

import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const fail = (why) => {
  console.error(`error: ${why}`);
  process.exit(1);
};

const [file, sigFile, version, pubkey] = process.argv.slice(2);
if (!pubkey) fail("usage: verify-updater-signature.mjs <file> <file.sig> <version> <pubkey>");

const lines = (base64) => Buffer.from(base64.trim(), "base64").toString("utf8").split("\n");

// minisign 공개키: "Ed" + 키 ID 8바이트 + Ed25519 공개키 32바이트.
const key = Buffer.from(lines(pubkey)[1] ?? "", "base64");
if (key.length !== 42 || key.toString("latin1", 0, 2) !== "Ed") fail("앱의 업데이터 공개키를 읽지 못했다.");
// minisign 서명: 알고리즘 2바이트("ED" 는 파일의 BLAKE2b-512 를, "Ed" 는 파일을 서명) + 키 ID 8바이트 + 서명 64바이트.
const [, body = "", trusted = "", global = ""] = lines(readFileSync(sigFile, "utf8"));
const signature = Buffer.from(body, "base64");
const algorithm = signature.toString("latin1", 0, 2);
if (signature.length !== 74 || !["ED", "Ed"].includes(algorithm)) fail(`${sigFile} 은 minisign 서명이 아니다.`);

const id = (bytes) => Buffer.from(bytes.subarray(2, 10)).reverse().toString("hex");
if (id(key) !== id(signature)) {
  fail(`서명한 키(${id(signature)})가 앱의 공개키(${id(key)})와 짝이 아니다. 비밀값을 고친다 — 앱의 공개키는 바꾸지 않는다.`);
}

const ed25519 = createPublicKey({
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]),
  format: "der",
  type: "spki",
});
const content = readFileSync(file);
const signed = algorithm === "ED" ? createHash("blake2b512").update(content).digest() : content;
const bytes = signature.subarray(10);
if (!verify(null, signed, ed25519, bytes)) fail(`${file} 의 서명이 맞지 않다.`);

const comment = trusted.replace(/^trusted comment: /, "").trimEnd();
if (!verify(null, Buffer.concat([bytes, Buffer.from(comment)]), ed25519, Buffer.from(global, "base64"))) {
  fail("신뢰 주석의 서명이 맞지 않다.");
}
if (!comment.split(/\s+/).includes(`version:${version}`)) fail(`신뢰 주석에 version:${version} 이 없다.`);
console.log(`updater: signature matches the app's public key ${id(key)}`);
