<script lang="ts">
  // Le refus du moteur, sa phrase seulement (jamais son code). Il vient sous les yeux, où que
  // soit la page (règle 133).
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  let { message }: { message: string } = $props();
  let ligne: HTMLElement;
  $effect(() => {
    void message;
    ligne.scrollIntoView({ block: "nearest" });
  });
</script>

<p class="refus" role="alert" bind:this={ligne}><CircleAlert size={18} /><span>{message}</span></p>
