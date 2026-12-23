// 화면들이 함께 쓰는 조각: 제목 줄, 불러오는 중, 서버가 쓴 문장의 목록.
import { CodeBlock, Heading, Spinner, Stack, Text } from "@develma/ui";
import type { ReactNode } from "react";
import type { Tone } from "./format";
import { t } from "./i18n/index.ts";

/** 화면을 바꾼 뒤와, 창을 연 단추가 사라졌을 때 초점이 갈 곳. 읽을 때의 제목이다. */
export const pageTitle = {
  get current() {
    return document.querySelector<HTMLElement>("main h1");
  },
};

export const alertColor = { ok: "success", info: "info", warn: "warn", error: "danger" } as const satisfies Record<Tone, string>;

/** 배지의 `info` 는 「꺼짐」, 「저장 전」처럼 알릴 일이 아닌 상태라 무채색이다. */
export const badgeColor = { ...alertColor, info: "default" } as const;

type PageHeadProps = { title: string; badge?: ReactNode; children?: ReactNode };

export function PageHead({ title, badge, children }: PageHeadProps) {
  return (
    <Stack direction="row" justify="between" align="center" gap="sm" wrap>
      <Heading level={1} size="md" tabIndex={-1}>
        {title} {badge}
      </Heading>
      {children && (
        <Stack direction="row" gap="sm" wrap>
          {children}
        </Stack>
      )}
    </Stack>
  );
}

export function Loading() {
  return (
    <Stack direction="row" align="center" gap="sm">
      <Spinner decorative />
      <Text color="muted">{t("app.loading")}</Text>
    </Stack>
  );
}

export function Hint({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <Text as="p" id={id} size="sm" color="muted">
      {children}
    </Text>
  );
}

export function Problems({ lines }: { lines: string[] }) {
  return (
    <ul className="problems">
      {lines.map((line, i) => (
        <li key={i}>
          <CodeBlock variant="plain">{line}</CodeBlock>
        </li>
      ))}
    </ul>
  );
}
