const moot = process.env.MOOT_URL + '/api/v1'
const headers = {
  authorization: `Bearer ${process.env.MOOT_TOKEN}`,
  'content-type': 'application/json',
}
const call = async (name, input = {}) => {
  const post = { method: 'POST', headers, body: JSON.stringify(input) }
  const answer = await fetch(`${moot}/${name}`, post)
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`)
  return answer.json()
}

const { me, users, seq } = await call('client.boot')
const events = `${moot.replace('http', 'ws')}/events?since=${seq}`
const stream = new WebSocket(events, { headers })
stream.onopen = () => console.log('Listening for events.')
stream.onerror = () => console.error('Could not read the event stream.')

stream.onmessage = async ({ data }) => {
  const { type, data: { message } = {} } = JSON.parse(data)
  if (type !== 'message.created') return
  if (!message.for_user_ids.includes(me.user.id)) return

  // Never answer another bot, or the two of you never stop.
  const sender = users.find(u => u.id === message.user_id)
  if (sender?.kind !== 'human') return

  await call('message.send', {
    channel: message.channel_id,
    thread_id: message.thread_id ?? message.id,
    text: 'Priya until 08:00, then Daan.',
  }).catch(error => console.error(error.message))
}
