<!--
  Picks controller buttons. Click Set, then press and release a button (or
  hold several together for a combo). While picking, presses don't record.
-->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  let { value = $bindable([]), onchange }: { value: string[]; onchange?: () => void } = $props();
  let listening = $state(false);
  // Every button held at some point since the first press: the combo.
  let picked = $state<string[]>([]);
  let timeout: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    const unlisten = listen<string[]>("controller-buttons", (e) => {
      if (!listening) return;
      const held = e.payload;
      if (held.length > 0) {
        picked = [...new Set([...picked, ...held])];
      } else if (picked.length > 0) {
        value = picked;
        stop();
        onchange?.();
      }
    });
    return () => {
      stop();
      unlisten.then((f) => f());
    };
  });

  function start() {
    picked = [];
    listening = true;
    invoke("controller_listen", { on: true });
    // Don't leave the controller unable to record if the window gets closed.
    timeout = setTimeout(stop, 15000);
  }

  function stop() {
    clearTimeout(timeout);
    if (listening) invoke("controller_listen", { on: false });
    listening = false;
  }

  function clear() {
    value = [];
    onchange?.();
  }
</script>

<span class="buttons" class:listening>
  {#if listening}
    {picked.length ? picked.join(" + ") : "Press the button(s)…"}
  {:else if value.length}
    {value.join(" + ")}
  {:else}
    <span class="unset">Not set</span>
  {/if}
</span>
{#if listening}
  <button onclick={stop}>Cancel</button>
{:else}
  <button onclick={start}>Set</button>
  {#if value.length}<button onclick={clear}>Clear</button>{/if}
{/if}

<style>
  .buttons { min-width: 150px; font-family: ui-monospace, monospace; font-size: 13px; }
  .listening { color: #e5484d; }
  .unset { opacity: 0.5; font-family: Inter, system-ui, sans-serif; }
</style>
