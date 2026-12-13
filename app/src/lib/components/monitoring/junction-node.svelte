<script lang="ts">
    import { Handle, Position, type NodeProps } from "@xyflow/svelte";

    let {}: NodeProps = $props();
</script>

<Handle type="target" position={Position.Top} />
<span class="tp-junction" aria-hidden="true"></span>
<Handle type="source" position={Position.Bottom} />
