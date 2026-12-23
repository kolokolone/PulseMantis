<script lang="ts">
  import { onMount } from "svelte";
  import { basicSetup, EditorView } from "codemirror";
  import { python } from "@codemirror/lang-python";
  import { completeFromList } from "@codemirror/autocomplete";
  let {
    value,
    change,
    locked,
  }: { value: string; change: (text: string) => void; locked: boolean } =
    $props();
  let host: HTMLDivElement, view: EditorView;
  export function jump(line: number, column: number) {
    const row = view.state.doc.line(Math.min(view.state.doc.lines, line));
    view.dispatch({
      selection: { anchor: Math.min(row.to, row.from + column - 1) },
      scrollIntoView: true,
    });
    view.focus();
  }
  onMount(() => {
    const lang = python();
    view = new EditorView({
      parent: host,
      doc: value,
      extensions: [
        basicSetup,
        lang,
        EditorView.editable.of(!locked),
        EditorView.cspNonce.of(
          document.querySelector<HTMLMetaElement>('meta[name="editor-nonce"]')
            ?.content ?? "",
        ),
        lang.language.data.of({
          autocomplete: completeFromList(
            [
              "Strategy",
              "Intent",
              "Plan",
              "on_start",
              "on_bar",
              "on_fill",
              "on_stop",
              "indicators",
              "parameters",
              "history",
              "instruments",
              "positions",
              "budget",
              "now_ms",
              "random",
              "state",
              "get",
            ].map((label) => ({ label, type: "variable" })),
          ),
        }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) change(u.state.doc.toString());
        }),
      ],
    });
    return () => view.destroy();
  });
</script>

<div bind:this={host}></div>

<style>
  div {
    background: #f8fafc;
    color: #121a23;
    font-size: 14px;
    overflow: auto;
    max-height: 520px;
    margin: 12px 0;
    border-radius: 6px;
  }
</style>
