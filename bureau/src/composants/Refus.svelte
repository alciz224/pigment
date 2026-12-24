<script lang="ts">
  // Le refus du moteur, sa phrase seulement (jamais son code).
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  let { message }: { message: string } = $props();
</script>

<p class="refus" role="alert"><CircleAlert size={18} /><span>{message}</span></p>
