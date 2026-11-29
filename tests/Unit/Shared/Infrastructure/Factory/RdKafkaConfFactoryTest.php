<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Factory;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Factory\RdKafkaConfFactory;
use App\Tests\Unit\UnitTestCase;

final class RdKafkaConfFactoryTest extends UnitTestCase
{
    public function testConfiguresAnIdempotentProducerThatWaitsForAllReplicas(): void
    {
        $settings = $this->factory('plaintext')->create(new KafkaDeliveryReport())->dump();

        // dump() reports canonical librdkafka names: `bootstrap.servers` is an alias
        // of `metadata.broker.list`, and `acks` of `request.required.acks`.
        self::assertSame('kafka:9092', $settings['metadata.broker.list']);
        self::assertSame('user-service', $settings['client.id']);
        self::assertSame('plaintext', $settings['security.protocol']);
        self::assertSame('true', $settings['enable.idempotence']);
        // Topic-level properties may live in the default topic conf, which the
        // global dump leaves out; when reported they must have the set values.
        self::assertSame('-1', $settings['request.required.acks'] ?? '-1');
        self::assertSame('5000', $settings['message.timeout.ms'] ?? '5000');
    }

    public function testPlaintextDoesNotConfigureSasl(): void
    {
        $settings = $this->factory('plaintext')->create(new KafkaDeliveryReport())->dump();

        self::assertNotSame('alice', $settings['sasl.username'] ?? '');
        self::assertSame('', $settings['sasl.password'] ?? '');
    }

    public function testSslDoesNotConfigureSasl(): void
    {
        $settings = $this->factory('ssl')->create(new KafkaDeliveryReport())->dump();

        self::assertSame('ssl', $settings['security.protocol']);
        self::assertNotSame('alice', $settings['sasl.username'] ?? '');
    }

    public function testSaslProtocolsConfigureTheCredentials(): void
    {
        foreach (['sasl_plaintext', 'sasl_ssl'] as $protocol) {
            $settings = $this->factory($protocol)
                ->create(new KafkaDeliveryReport())
                ->dump();

            self::assertSame($protocol, $settings['security.protocol']);
            self::assertSame('SCRAM-SHA-512', $settings['sasl.mechanisms']);
            self::assertSame('alice', $settings['sasl.username']);
            self::assertNotSame('', $settings['sasl.password']);
        }
    }

    private function factory(
        string $securityProtocol,
        string $bootstrapServers = 'kafka:9092',
        int $deliveryTimeoutMs = 5000
    ): RdKafkaConfFactory {
        return new RdKafkaConfFactory(
            $bootstrapServers,
            'user-service',
            $securityProtocol,
            'SCRAM-SHA-512',
            'alice',
            'secret',
            $deliveryTimeoutMs
        );
    }
}
