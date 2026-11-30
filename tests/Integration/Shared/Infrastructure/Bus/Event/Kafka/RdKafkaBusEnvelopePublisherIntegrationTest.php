<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Application\DTO\BusEnvelope;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaPublishException;
use App\Shared\Infrastructure\Bus\Event\Kafka\RdKafkaBusEnvelopePublisher;
use App\Shared\Infrastructure\Factory\RdKafkaConfFactory;
use App\Tests\Integration\IntegrationTestCase;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use RdKafka\Conf;
use RdKafka\KafkaConsumer;
use RdKafka\Producer;

/**
 * Talks to the real broker of the `kafka` compose service (make start) and
 * reads back what the publisher wrote, exactly as notification-service would.
 */
final class RdKafkaBusEnvelopePublisherIntegrationTest extends IntegrationTestCase
{
    private const OWNER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const READ_TIMEOUT_SECONDS = 30;

    private string $topic;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->topic = 'notifications-it-' . bin2hex(random_bytes(6));
    }

    public function testTheEnvelopeReachesTheTopicKeyedByTheOwner(): void
    {
        $envelope = $this->envelope('0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44');

        $this->publisher($this->brokers(), 5000)->publish($envelope);

        $records = $this->readRecords(1);
        self::assertCount(1, $records);
        self::assertSame(BusEnvelopeEncoderFixture::encode($envelope), $records[0]['payload']);
        self::assertSame(self::OWNER_ID, $records[0]['key']);
        self::assertSame($envelope->id(), json_decode($records[0]['payload'], true)['id']);
    }

    public function testARetriedPublishCarriesTheSameEnvelopeIdForTheConsumerToDeduplicate(): void
    {
        $envelope = $this->envelope('0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e66');
        $publisher = $this->publisher($this->brokers(), 5000);

        $publisher->publish($envelope);
        $publisher->publish($envelope);

        $records = $this->readRecords(2);
        self::assertCount(2, $records);
        self::assertSame(
            json_decode($records[0]['payload'], true)['id'],
            json_decode($records[1]['payload'], true)['id']
        );
    }

    public function testAnUnreachableBrokerFailsThePublish(): void
    {
        $publisher = $this->publisher('localhost:1', 300);

        $this->expectException(KafkaPublishException::class);

        $publisher->publish($this->envelope('0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e77'));
    }

    private function publisher(string $brokers, int $deliveryTimeoutMs): RdKafkaBusEnvelopePublisher
    {
        $report = new KafkaDeliveryReport();
        $factory = new RdKafkaConfFactory(
            $brokers,
            'user-service-it',
            'plaintext',
            '',
            '',
            '',
            $deliveryTimeoutMs
        );
        $conf = $factory->create($report);

        return new RdKafkaBusEnvelopePublisher(
            new Producer($conf),
            $report,
            BusEnvelopeEncoderFixture::create(),
            $factory->createTopicConf(),
            $this->topic,
            $deliveryTimeoutMs
        );
    }

    /**
     * @return list<array{payload: string, key: string}>
     */
    private function readRecords(int $expected): array
    {
        $consumer = $this->consumer();
        $records = [];
        $missing = $expected;
        $deadline = time() + self::READ_TIMEOUT_SECONDS;

        while ($missing > 0 && time() < $deadline) {
            $message = $consumer->consume(1000);

            if ($message->err === RD_KAFKA_RESP_ERR_NO_ERROR) {
                $records[] = [
                    'payload' => (string) $message->payload,
                    'key' => (string) $message->key,
                ];
                --$missing;
            }
        }

        $consumer->close();

        return $records;
    }

    private function consumer(): KafkaConsumer
    {
        $conf = new Conf();
        $conf->set('bootstrap.servers', $this->brokers());
        $conf->set('group.id', 'user-service-it-' . bin2hex(random_bytes(6)));
        $conf->set('auto.offset.reset', 'earliest');
        $conf->set('enable.auto.commit', 'false');
        $consumer = new KafkaConsumer($conf);
        $consumer->subscribe([$this->topic]);

        return $consumer;
    }

    private function brokers(): string
    {
        return (string) getenv('KAFKA_BOOTSTRAP_SERVERS');
    }

    private function envelope(string $id): BusEnvelope
    {
        return new BusEnvelope(
            $id,
            'user.account.password_changed',
            '2026-11-28T10:15:30Z',
            ['code' => 'password_changed'],
            self::OWNER_ID
        );
    }
}
