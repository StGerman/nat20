-- Friendly Joybuzzer (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "Make
-- a melee spell attack with advantage [...] treating each damage die as if you had
-- rolled the maximum amount."
local SHOCK = "nat20_core::effect.item.friendly_joybuzzer_shock"
local ACTION = "nat20_core::action.item.shock_with_friendly_joybuzzer"

---@type D20CheckHookFn
local function d20_check_hook(engine_state, entity, d20_check)
    if d20_check.action_id == ACTION then
        d20_check:add_advantage("advantage", SHOCK)
    end
end

---@type DamageRollResultHookFn
local function damage_roll_result_hook(engine_state, entity, damage_roll_result, action, resolution)
    if action.action_id == ACTION then
        damage_roll_result:clamp_damage_dice_min(8)
    end
end

return {
    d20_check_hook = d20_check_hook,
    damage_roll_result_hook = damage_roll_result_hook,
}
