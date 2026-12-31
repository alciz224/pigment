<script lang="ts">
  // Le refus du moteur, sa phrase seulement ; il vient sous les yeux (règle 133).
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  let { message }: { message: string } = $props();
  let ligne: HTMLElement;
  $effect(() => {
    void message;
    ligne.scrollIntoView({ block: "nearest" });
  });
</script>

<p class="refus" role="alert" bind:this={ligne}><CircleAlert size={20} /><span>{message}</span></p>
