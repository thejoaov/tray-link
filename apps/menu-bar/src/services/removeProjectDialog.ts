import { EmitterSubscription, Platform } from 'react-native'

import { DeviceEventEmitter } from '../modules/DeviceEventEmitter'

export type PendingProjectRemove = {
  id: string
  name: string
  path: string
  deleteFromDiskDefault: boolean
}

export type ConfirmProjectRemovePayload = {
  id: string
  path: string
  deleteFromDisk: boolean
}

const CONFIRM_PROJECT_REMOVE_EVENT = 'confirmProjectRemove'
const PROJECT_REMOVED_EVENT = 'projectRemoved'

type RemovalBridge = {
  requestProjectRemoval?: (id: string) => Promise<void>
}

export const requestRustProjectRemoval = (id: string): Promise<void> | undefined => {
  if (Platform.OS !== 'web') return undefined
  const { requireElectronModule } = require('@tray-link/rn-electron-modules') as {
    requireElectronModule: <T>(name: string) => T
  }
  return requireElectronModule<RemovalBridge>('MenuBar').requestProjectRemoval?.(id)
}

export const subscribeProjectRemoved = (listener: (id: string) => void): EmitterSubscription =>
  DeviceEventEmitter.addListener(PROJECT_REMOVED_EVENT, listener)

let pendingProjectRemove: PendingProjectRemove | null = null

export const setPendingProjectRemove = (pending: PendingProjectRemove) => {
  pendingProjectRemove = pending
}

export const getPendingProjectRemove = () => pendingProjectRemove

export const clearPendingProjectRemove = () => {
  pendingProjectRemove = null
}

export const confirmPendingProjectRemove = (payload: ConfirmProjectRemovePayload) => {
  DeviceEventEmitter.emit(CONFIRM_PROJECT_REMOVE_EVENT, payload)
}

export const subscribeProjectRemoveConfirm = (
  listener: (payload: ConfirmProjectRemovePayload) => void,
): EmitterSubscription => {
  return DeviceEventEmitter.addListener(CONFIRM_PROJECT_REMOVE_EVENT, listener)
}
