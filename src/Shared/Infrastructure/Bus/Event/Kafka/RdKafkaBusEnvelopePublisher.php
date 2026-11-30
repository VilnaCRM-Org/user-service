<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Application\Bus\Event\BusEnvelopePublisherInterface;
use App\Shared\Application\DTO\BusEnvelope;
use RdKafka\Exception as RdKafkaException;
use RdKafka\Producer;
use RdKafka\TopicConf;

/**
 * Publishes bus envelopes to Kafka with ext-rdkafka.
 *
 * The producer is idempotent and waits for all in-sync replicas (see
 * RdKafkaConfFactory). The call blocks until the broker acknowledged the
 * record or the timeout passed, and throws then, so the Messenger worker that
 * calls it retries the message. After a fatal producer error it throws
 * KafkaProducerFatalException, which stops the worker so that Supervisor
 * restarts it.
 */
final readonly class RdKafkaBusEnvelopePublisher implements BusEnvelopePublisherInterface
{
    /**
     * The flush outlives the delivery timeout of the producer, so a record is
     * either acknowledged or already failed when the flush returns, and the
     * retry of a failed record never races a late acknowledgement.
     */
    private const FLUSH_GRACE_MS = 2000;

    public function __construct(
        private Producer $producer,
        private KafkaDeliveryReport $deliveryReport,
        private BusEnvelopeEncoder $encoder,
        private TopicConf $topicConf,
        private string $topic,
        private int $deliveryTimeoutMs
    ) {
    }

    #[\Override]
    public function publish(BusEnvelope $envelope): void
    {
        $this->assertProducerIsAlive();
        $this->deliveryReport->reset();

        $this->produce($envelope);
        $this->producer->poll(0);

        $result = $this->producer->flush(
            $this->deliveryTimeoutMs + self::FLUSH_GRACE_MS
        );
        $this->assertProducerIsAlive();
        if ($result !== RD_KAFKA_RESP_ERR_NO_ERROR) {
            throw new KafkaNotFlushedException($envelope->id(), $result);
        }

        $failure = $this->deliveryReport->failure();
        if ($failure !== null) {
            throw new KafkaNotDeliveredException($envelope->id(), $failure);
        }
    }

    /**
     * librdkafka can record a fatal error before the error callback has run.
     * produce() then throws with the fatal code, which must stop the worker
     * like a fatal error that the callback reported; others stay retryable.
     */
    private function produce(BusEnvelope $envelope): void
    {
        try {
            $this->producer->newTopic($this->topic, $this->topicConf)->produce(
                RD_KAFKA_PARTITION_UA,
                0,
                $this->encoder->encode($envelope),
                $envelope->key()
            );
        } catch (RdKafkaException $exception) {
            if ($exception->getCode() === RD_KAFKA_RESP_ERR__FATAL) {
                throw new KafkaProducerFatalException($exception->getMessage(), $exception);
            }

            throw $exception;
        }
    }

    private function assertProducerIsAlive(): void
    {
        $fatalError = $this->deliveryReport->fatalError();
        if ($fatalError !== null) {
            throw new KafkaProducerFatalException($fatalError);
        }
    }
}
