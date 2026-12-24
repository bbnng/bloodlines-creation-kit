//! The commands objects take, with the value each really needs, read out of `vampire.dll`: the class
//! list that comes with the SDK is wrong about some 60 of them. Python calls them by these exact names.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    Number,
    Whole,
    YesNo,
    Text,
}

const INPUTS: [(Takes, &str); 5] = [
    (Takes::Nothing, "Activate BarterBegin BarterEnd BeginMorph BeginSentence BeginSequence Break CallCurrentFloorOutputs \
     CancelSequence ChangeNow CheckNow CheckVisibility ClearActiveDisciplines ClearDialogCombatTimers ClearParent \
     ClearPatrolPath Close CloseWindow Compare ConstraintBroken ConvertTarget CreateControllerNPC Deactivate \
     DeleteItems Detach Disable DisableFlagClient DisableFlagNPC DisableHint DisableOutputs DisplayWindow DontWalk \
     Enable EnableFlagClient EnableFlagNPC EnableHint EnableOutputs EnableRefire EndCamera EndShot Explode Fade \
     Faint FireTimer FleeAndDie FlingNow FlyAway FrenzyTrigger HideSprite Holster Hurt HurtNow ImmobilizePlayer \
     Impact InPass InputReleased InputTargeted Kill Lock LookAtEntityDefault MakePlayerUnkillable ManBatStun \
     MobilizePlayer MoveBackwards MoveForwards MoveToDest MoveToHome MoveToPosition Open OpenWindow Pause \
     PauseTimer PickRandom PlayAsCameraPosition PlayAsCameraTarget PlayFloat PlayOneOffSound PlaySound Press Remove \
     RemoveCamera RemoveControllerNPC RemoveDisciplines RemoveDisciplinesNow ResetTimer RestartTimer Resume Reverse \
     RotateToDest RotateToHome ScriptHide ScriptUnhide SetBodyAsCameraTarget SetHeadAsCameraTarget ShakeAndFling \
     Shoot ShowMessage SparkOnce Spawn SpawnDust Start StartAttacking StartBackward StartCamera StartFire \
     StartForward StartMoving StartPlayerDialogRemote StartSchedule StartShake StartShaking StartShot StartSpark \
     StartTimer StartTransformation StartWaves Stop StopMoving StopShake StopShaking StopSound StopSpark StopWaves \
     StrikeOnce Teleport Test Toggle ToggleFlagClient ToggleFlagNPC ToggleLock ToggleSound ToggleSpark ToggleSprite \
     TransformModel Trigger TurnOff TurnOn UnhideCutsceneInterferingEntities Unlock UpdateActors Wake Walk"),
    (Takes::Number, "Amplitude DisableCover Divide Extinguish ExtinguishTemporary FadeBodyAsCameraTarget FadeGlobalWetness \
     FadeHeadAsCameraTarget FadeIn FadeOut FadeOutKill Noise Pitch RefireTime RestoreCameraToPlayerControl \
     SetCompareValue SetEndDist SetFOV SetMagnitude SetMovementMultiplier SetPosition SetRateScale SetScrollSpeed \
     SetSkinFadeTime SetSpeechVolume SetSpeed SetSpringConstant SetSpringDamping SetSpringLength SetStartDist \
     SetTargetSpeed SetValue SetValueCompare StartPlayerDialog StartPlayerDialogUnforced StopHUDParticle Subtract \
     Volume Width scale"),
    (Takes::Text, "AddEntityToContainer AwardExp AwardExperience ChangeFile ChangeSchedule FadeToPattern FollowEntity \
     FollowPatrolPath GiveItem LookAtEntityCenter LookAtEntityEye LookAtEntityOrigin PlayDialogFile PlayHUDParticle \
     SetAnimation SetAttached SetBodygroup SetCamera SetDefaultDialogCamera SetDontFacePlayerInDialog \
     SetFollowerBoss SetFollowerType SetNextPathCorner SetParent SetRelationship SetScriptedDiscipline \
     SetSoundOverrideEnt SetUserData SetZombieAIType SetupPatrolType SnapToKeyframe SpawnItemInContainer \
     SpawnTempParticle TweakParam WalkToNode Whisper"),
    (Takes::Whole, "AddHealth Alpha BloodHeal Bloodgain Bloodloss ChangeMasqueradeLevel FadeToSkin FrenzyCheck FrenzyUpdate \
     GotoFloor GrenadeEnter GrenadeExit HumanityAdd HungerCheck InValueDelta InsertSound ManBatFlyBegin MoneyAdd \
     MoneyRemove RemoveHealth ResetDifficulty SetAggressiveness SetAttachType SetCriminalLevel SetDamageable \
     SetDebris SetFakeSilence SetHealth SetInvestigateLevel SetInvestigateMode SetInvestigateModeCombat SetMoney \
     SetSafeArea SetSkin SetState SetSupernaturalLevel SetToDamageLevel SignalVulnerable SnapToFloor TakeDamage \
     ToggleDoorState TriggerCombat WillTalk"),
    (Takes::YesNo, "AIEnable AllowAlertLookaround AllowKickHintUse AllowOpenDoors DisableThink MakeInvincible SetBossMonster \
     SetCausesImpactDamage SetCopWaitArea SetFallToGround SetNoFrenzyArea SetNosferatuTolerant StayEntrenched \
     UseInteresting"),
];

/// All of them.
pub fn all_inputs() -> impl Iterator<Item = &'static str> {
    INPUTS.iter().flat_map(|i| i.1.split_whitespace())
}

/// The exact name of a command and what it needs; `None` if Python cannot give it.
pub fn input(name: &str) -> Option<(&'static str, Takes)> {
    INPUTS.iter().find_map(|(takes, names)| Some((names.split_whitespace().find(|n| n.eq_ignore_ascii_case(name))?, *takes)))
}
