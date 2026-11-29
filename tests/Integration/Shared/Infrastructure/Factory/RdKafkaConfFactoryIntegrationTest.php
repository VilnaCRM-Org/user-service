<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Infrastructure\Factory;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Factory\RdKafkaConfFactory;
use App\Tests\Integration\IntegrationTestCase;
use RdKafka\Producer;

/**
 * Needs the real ext-rdkafka: it opens a connection to an unreachable broker
 * and waits for librdkafka to report the failed delivery.
 */
final class RdKafkaConfFactoryIntegrationTest extends IntegrationTestCase
{
    public function testReportsAFailedDeliveryToTheDeliveryReport(): void
    {
        if (!extension_loaded('rdkafka')) {
            self::markTestSkipped('The delivery callback needs the real ext-rdkafka.');
        }

        $report = new KafkaDeliveryReport();
        $factory = $this->factory();
        $producer = new Producer($factory->create($report));

        $topic = $producer->newTopic('notifications', $factory->createTopicConf());
        $topic->produce(RD_KAFKA_PARTITION_UA, 0, 'payload');
        $producer->flush(5000);

        self::assertNotNull($report->failure());
    }

    private function factory(): RdKafkaConfFactory
    {
        return new RdKafkaConfFactory(
            'localhost:1',
            'user-service',
            'plaintext',
            'SCRAM-SHA-512',
            'alice',
            'secret',
            500
        );
    }
}
